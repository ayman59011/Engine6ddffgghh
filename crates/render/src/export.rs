use crate::{media, resolve, Renderer};
use image::codecs::gif::{GifEncoder, Repeat};
use std::io::{Read, Write};
use std::path::Path;
use std::process::Stdio;
use studio_core::{Content, Project};

/// Writes the project to `out` as .mp4, .gif or .png (the frame at `at` seconds).
/// `progress` gets 0 to 1 and returns false to cancel. The file appears only when complete.
pub fn export(
    p: &Project,
    base: &Path,
    out: &Path,
    at: f32,
    progress: &mut dyn FnMut(f32) -> bool,
) -> Result<(), String> {
    let kind = out.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    let part = out.with_extension(format!("part.{kind}"));
    let mut renderer = Renderer::new(base);
    let result = match kind.as_str() {
        "png" => renderer.frame(p, at, 1.0).and_then(|f| f.save_png(&part).map_err(|e| e.to_string())),
        "gif" => gif(&mut renderer, p, &part, progress),
        "mp4" => mp4(&mut renderer, p, base, &part, progress),
        _ => return Err("export to .mp4, .gif or .png".into()),
    }
    .and_then(|_| std::fs::rename(&part, out).map_err(|e| e.to_string()));
    if result.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    result
}

/// RGBA with alpha removed against black, as video has no transparency.
fn frame(r: &mut Renderer, p: &Project, i: u32) -> Result<Vec<u8>, String> {
    let mut data = r.frame(p, i as f32 / p.fps as f32, 1.0)?.take();
    data.as_chunks_mut::<4>().0.iter_mut().for_each(|px| px[3] = 255);
    Ok(data)
}

fn gif(r: &mut Renderer, p: &Project, out: &Path, progress: &mut dyn FnMut(f32) -> bool) -> Result<(), String> {
    let file = std::fs::File::create(out).map_err(|e| e.to_string())?;
    let mut encoder = GifEncoder::new_with_speed(std::io::BufWriter::new(file), 10);
    encoder.set_repeat(Repeat::Infinite).map_err(|e| e.to_string())?;
    let total = p.frame_count();
    for i in 0..total {
        let data = frame(r, p, i)?;
        let buffer = image::RgbaImage::from_raw(p.width, p.height, data).ok_or("bad frame")?;
        let delay = image::Delay::from_numer_denom_ms(1000, p.fps);
        encoder.encode_frame(image::Frame::from_parts(buffer, 0, 0, delay)).map_err(|e| e.to_string())?;
        if !progress((i + 1) as f32 / total as f32) {
            return Err("cancelled".into());
        }
    }
    Ok(())
}

fn mp4(
    r: &mut Renderer,
    p: &Project,
    base: &Path,
    out: &Path,
    progress: &mut dyn FnMut(f32) -> bool,
) -> Result<(), String> {
    let mut command = media::tool("ffmpeg");
    command.args(["-v", "error", "-y", "-f", "rawvideo", "-pix_fmt", "rgba"]).args([
        "-s",
        &format!("{}x{}", p.width, p.height),
        "-r",
        &p.fps.to_string(),
        "-i",
        "pipe:0",
    ]);

    // Sound from audio and video layers, each delayed to where its layer starts.
    let mut filters = Vec::new();
    for l in p.layers.iter().filter(|l| l.visible && l.start < p.duration) {
        let (Content::Audio { path, offset, volume } | Content::Video { path, offset, volume }) = &l.content else {
            continue;
        };
        let file = resolve(base, path);
        if *volume <= 0.0 || !media::probe(&file)?.has_audio {
            continue;
        }
        let n = filters.len() + 1;
        command
            .args(["-protocol_whitelist", "file,pipe", "-ss", &offset.max(0.0).to_string()])
            .args(["-t", &(l.end.min(p.duration) - l.start).to_string(), "-i"])
            .arg(media::input(&file));
        let ms = (l.start * 1000.0).round() as u64;
        filters.push(format!("[{n}:a]adelay={ms}:all=1,volume={}[a{n}]", volume.min(4.0)));
    }
    command.args(["-map", "0:v"]);
    if !filters.is_empty() {
        let inputs: String = (1..=filters.len()).map(|n| format!("[a{n}]")).collect();
        let graph = format!("{};{inputs}amix=inputs={}:normalize=0[mix]", filters.join(";"), filters.len());
        command.args(["-filter_complex", &graph, "-map", "[mix]", "-c:a", "aac", "-b:a", "192k"]);
    }
    command
        // H.264 needs even sides.
        .args(["-vf", "pad=ceil(iw/2)*2:ceil(ih/2)*2", "-c:v", "libx264", "-preset", "medium", "-crf", "20"])
        .args(["-pix_fmt", "yuv420p", "-movflags", "+faststart", "-t", &p.duration.to_string()])
        .arg(media::input(out))
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());

    let mut child = command.spawn().map_err(|e| format!("MP4 export needs ffmpeg installed ({e})"))?;
    let mut stderr = child.stderr.take().ok_or("no error output")?;
    let errors = std::thread::spawn(move || {
        let mut s = String::new();
        let _ = stderr.read_to_string(&mut s);
        s
    });
    let mut stdin = child.stdin.take().ok_or("no input")?;
    let total = p.frame_count();
    let mut failed = None;
    for i in 0..total {
        match frame(r, p, i) {
            // A write error means ffmpeg stopped; its message is reported below.
            Ok(data) => {
                if stdin.write_all(&data).is_err() {
                    break;
                }
            }
            Err(e) => failed = Some(e),
        }
        if failed.is_none() && !progress((i + 1) as f32 / total as f32) {
            failed = Some("cancelled".into());
        }
        if failed.is_some() {
            let _ = child.kill();
            break;
        }
    }
    drop(stdin);
    let status = child.wait().map_err(|e| e.to_string())?;
    let message = errors.join().unwrap_or_default();
    match failed {
        Some(e) => Err(e),
        None if !status.success() => Err(format!("ffmpeg: {}", message.trim())),
        None => Ok(()),
    }
}
