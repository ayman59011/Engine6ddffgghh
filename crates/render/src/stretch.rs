//! The sound of a clip whose speed changes, at its own pitch and in step with the picture.
//! It is made once and kept as a file, which the mix then reads like any other sound.
use crate::media;
use std::hash::{Hash, Hasher};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Duration;
use studio_core::Layer;

/// The sound of the whole clip, from its start to its end on the timeline.
/// `clean` is a filter for the original sound, or empty.
pub fn ready(l: &Layer, file: &Path, clean: &str) -> Result<PathBuf, String> {
    let text = |e: std::io::Error| e.to_string();
    let changed = std::fs::metadata(file).and_then(|m| m.modified()).map_err(text)?;
    let mut key = std::collections::hash_map::DefaultHasher::new();
    let span = (l.source_time(l.start).unwrap_or(0.0), l.source_time(l.end).unwrap_or(0.0));
    let pace: Vec<[u32; 2]> = l.pace.iter().map(|p| [p.at.to_bits(), p.speed.to_bits()]).collect();
    (1, file, changed, clean, pace, l.speed.to_bits(), span.0.to_bits(), span.1.to_bits()).hash(&mut key);
    (l.end - l.start).to_bits().hash(&mut key);
    let folder = std::env::temp_dir().join("motion-studio-sound");
    let out = folder.join(format!("{:016x}.wav", key.finish()));
    if out.is_file() {
        return Ok(out);
    }
    std::fs::create_dir_all(&folder).map_err(text)?;
    forget_old(&folder);

    let (first, last) = (span.0.min(span.1), span.0.max(span.1));
    // Full quality, but less for hours of sound, to fit in memory.
    let rate = (48000.0 * (1800.0 / (last - first)).min(1.0)).round();
    let turn = if l.reverse { "areverse," } else { "" };
    let data = media::tool("ffmpeg")
        .args(["-v", "quiet", "-nostdin", "-protocol_whitelist", "file,pipe"])
        .args(["-ss", &first.to_string(), "-t", &(last - first).to_string(), "-i"])
        .arg(media::input(file))
        .args(["-vn", "-af", &format!("{turn}{clean}anull"), "-ac", "2", "-ar", &rate.to_string()])
        .args(["-f", "s16le", "pipe:1"])
        .output()
        .map_err(text)?
        .stdout;
    let sound: Vec<[i16; 2]> =
        data.chunks_exact(4).map(|b| [i16::from_le_bytes([b[0], b[1]]), i16::from_le_bytes([b[2], b[3]])]).collect();
    drop(data);
    let length = ((l.end - l.start) * rate) as usize;
    let sound = stretch(&sound, length, rate, |t| (l.source_time(l.start + t).unwrap_or(0.0) - span.0).abs());

    let part = folder.join(format!("{:016x}-{}.part", key.finish(), std::process::id()));
    let mut f = std::io::BufWriter::new(std::fs::File::create(&part).map_err(text)?);
    f.write_all(&header(sound.len() as u32, rate as u32)).map_err(text)?;
    for [a, b] in sound {
        f.write_all(&a.to_le_bytes()).and_then(|_| f.write_all(&b.to_le_bytes())).map_err(text)?;
    }
    f.into_inner().map_err(|e| e.to_string())?;
    std::fs::rename(&part, &out).map_err(text)?;
    Ok(out)
}

/// Removes sounds made more than a day ago. They are made again when needed.
fn forget_old(folder: &Path) {
    let day = Duration::from_secs(24 * 3600);
    for file in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        let old = file.metadata().and_then(|m| m.modified()).is_ok_and(|m| m.elapsed().is_ok_and(|e| e > day));
        if old {
            let _ = std::fs::remove_file(file.path());
        }
    }
}

/// The start of a WAV file of 16-bit stereo.
fn header(frames: u32, rate: u32) -> Vec<u8> {
    let size = frames * 4;
    let mut h = Vec::with_capacity(44);
    h.extend(b"RIFF");
    h.extend((size + 36).to_le_bytes());
    h.extend(b"WAVEfmt ");
    h.extend(16u32.to_le_bytes());
    h.extend([1, 0, 2, 0]);
    h.extend(rate.to_le_bytes());
    h.extend((rate * 4).to_le_bytes());
    h.extend([4, 0, 16, 0]);
    h.extend(b"data");
    h.extend(size.to_le_bytes());
    h
}

/// Lays short overlapping pieces of `sound` one after another. Each is taken from where the picture
/// is at that moment (`place`, in seconds), give or take a few milliseconds, so that its waves go
/// on from the piece before.
fn stretch(sound: &[[i16; 2]], length: usize, rate: f32, place: impl Fn(f32) -> f32) -> Vec<[i16; 2]> {
    let hop = (rate * 0.015) as usize;
    let slack = (rate * 0.008) as isize;
    let get = |i: isize| usize::try_from(i).ok().and_then(|i| sound.get(i)).copied().unwrap_or([0, 0]);
    let mono = |i: isize| {
        let [a, b] = get(i);
        a as f32 + b as f32
    };
    let mut out = vec![[0i16; 2]; length];
    // Where the piece before would go on.
    let mut next = (place(0.0) * rate) as isize;
    for start in (0..length).step_by(hop) {
        let wish = (place(start as f32 / rate) * rate) as isize;
        let like = |from: isize, step: usize| {
            let (mut same, mut power) = (0.0f32, 1.0f32);
            for i in (0..hop as isize).step_by(step) {
                let (a, b) = (mono(next + i), mono(from + i));
                same += a * b;
                power += b * b;
            }
            same / power.sqrt()
        };
        let best = |around: isize, reach: isize, every: usize, step: usize| {
            let all = (around - reach..=around + reach).step_by(every).map(|f| (like(f, step), f));
            all.max_by(|a, b| a.0.total_cmp(&b.0)).map_or(around, |b| b.1)
        };
        // At the usual speed the sound simply goes on.
        let from = if (next - wish).abs() <= 1 {
            next
        } else {
            let near = best(wish, slack, 6, 6);
            best(near, 5, 1, 2)
        };
        for i in 0..hop.min(length - start) {
            let k = 0.5 - 0.5 * (std::f32::consts::PI * i as f32 / hop as f32).cos();
            let (a, b) = (get(next + i as isize), get(from + i as isize));
            out[start + i] = [0, 1].map(|c| (a[c] as f32 * (1.0 - k) + b[c] as f32 * k).round() as i16);
        }
        next = from + hop as isize;
    }
    out
}
