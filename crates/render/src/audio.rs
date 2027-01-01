//! The sound of a project as one ffmpeg mix, used by export and by playback.
use crate::{media, resolve, stretch};
use std::path::Path;
use std::process::Command;
use studio_core::{Content, Ease, Layer, Project, Tone, Track, Voice};

/// Adds an input for every layer heard after `from` seconds, numbered from `first`.
/// Returns the filter graph that mixes them into `[mix]`, or None if there is no sound.
pub fn add_inputs(
    command: &mut Command,
    p: &Project,
    base: &Path,
    from: f32,
    first: usize,
) -> Result<Option<String>, String> {
    add_pages(command, &[(p, 0.0)], base, from, first)
}

/// The same for several projects, each of which begins at its own second. `from` is within all of them.
pub fn add_pages(
    command: &mut Command,
    pages: &[(&Project, f32)],
    base: &Path,
    from: f32,
    first: usize,
) -> Result<Option<String>, String> {
    let mut filters = Vec::new();
    let mut ducks = Vec::new();
    for (p, at, l) in pages.iter().flat_map(|(p, at)| p.layers.iter().map(move |l| (p, at, l))) {
        let end = l.end.min(p.duration);
        let begin = l.start.max(from);
        let (Content::Audio { path, volume, .. } | Content::Video { path, volume, .. }) = &l.content else {
            continue;
        };
        if !l.visible || l.muted || l.freeze.is_some() || *volume <= 0.0 || end - begin < 0.01 {
            continue;
        }
        let file = resolve(base, path);
        if !media::probe(&file)?.has_audio {
            continue;
        }
        let n = filters.len();
        let clean = if l.denoise > 0.0 {
            format!("highpass=f=80,afftdn=nr={:.1}:nf=-25:tn=1,", 6.0 + 24.0 * l.denoise.min(1.0))
        } else {
            String::new()
        };
        let prepare = if l.pace.is_empty() {
            let (a, b) = (l.source_time(begin).unwrap_or(0.0), l.source_time(end).unwrap_or(0.0));
            command
                .args(["-protocol_whitelist", "file,pipe", "-ss", &a.min(b).to_string()])
                .args(["-t", &(a - b).abs().to_string(), "-i"])
                .arg(media::input(&file));
            // atempo changes speed without changing pitch; one step reaches no lower than 0.5.
            let tempo = if l.speed < 0.5 {
                format!("atempo=0.5,atempo={}", l.speed * 2.0)
            } else {
                format!("atempo={}", l.speed)
            };
            format!("{}asetpts=PTS-STARTPTS,{clean}{tempo}", if l.reverse { "areverse," } else { "" })
        } else {
            let ready = stretch::ready(l, &file, &clean)?;
            command
                .args(["-protocol_whitelist", "file,pipe", "-ss", &(begin - l.start).to_string()])
                .args(["-t", &(end - begin).to_string(), "-i"])
                .arg(media::input(&ready));
            "asetpts=PTS-STARTPTS".to_string()
        };
        let mut gain = format!("{}*{}", volume.min(4.0), level(&l.volume, begin));
        if l.fade_in > 0.0 {
            gain = format!("{gain}*min(1,(t+{})/{})", begin - l.start, l.fade_in);
        }
        if l.fade_out > 0.0 {
            gain = format!("{gain}*max(0,min(1,({}-t)/{}))", l.end - begin, l.fade_out);
        }
        ducks.push(l.duck);
        let delay = ((at + begin - from) * 1000.0).round() as u64;
        // Some versions of ffmpeg lose the time of a sound that goes through atempo and adelay, which
        // spoils the whole sound of a video. It is counted anew.
        filters.push(format!(
            "[{}:a]{prepare}{},volume='{gain}':eval=frame,adelay={delay}:all=1,asetpts=N/SR/TB[a{n}]",
            first + n,
            tone(&l.tone)
        ));
    }
    if filters.is_empty() {
        return Ok(None);
    }
    Ok(Some(format!("{};{}", filters.join(";"), mix(&ducks))))
}

/// Filters, each after a comma, that change the tone of a sound. All of them are in every ffmpeg.
fn tone(t: &Tone) -> String {
    if *t == Tone::default() {
        return String::new();
    }
    const RATE: f32 = 48000.0;
    let mut f = vec![format!("aformat=sample_fmts=fltp:sample_rates={RATE}:channel_layouts=stereo")];
    if t.pitch != 0.0 {
        // Played faster or slower, which changes the pitch, and then brought back to its length.
        let k = 2f32.powf(t.pitch / 12.0);
        f.push(format!("asetrate={:.0},aresample={RATE},atempo={:.6}", RATE * k, 1.0 / k));
    }
    match t.voice {
        Voice::Plain => {}
        Voice::Phone => {
            f.push("highpass=f=350,highpass=f=350,lowpass=f=3000,lowpass=f=3000,volume=1.6".into());
        }
        // Every window becomes one click in its middle, so all of them hum on the same low note.
        Voice::Robot => {
            f.push("afftfilt=real='hypot(re,im)*cos(PI*b)':imag='0':win_size=1024:overlap=0.5".into());
        }
    }
    if t.bass != 0.0 {
        f.push(format!("bass=g={}:f=120", t.bass));
    }
    if t.middle != 0.0 {
        f.push(format!("equalizer=f=1200:t=q:w=0.7:g={}", t.middle));
    }
    if t.treble != 0.0 {
        f.push(format!("treble=g={}:f=5000", t.treble));
    }
    if t.even > 0.0 {
        let (ratio, makeup) = (1.0 + 5.0 * t.even, 1.0 + 3.0 * t.even);
        f.push(format!("acompressor=threshold=0.06:ratio={ratio}:attack=8:release=200:makeup={makeup}"));
    }
    if t.room > 0.0 {
        // Two sets of repeats multiply into many, too close together to be told apart.
        let taps = |list: &[f32], low: f32| {
            let list: Vec<(f32, f32)> =
                list.iter().map(|ms| (ms * (0.5 + t.room), low * 0.5f32.powf(ms / 120.0))).collect();
            let join = |part: &dyn Fn(&(f32, f32)) -> f32| {
                list.iter().map(|v| format!("{:.4}", part(v))).collect::<Vec<_>>().join("|")
            };
            format!("aecho=1:1:{}:{}", join(&|v| v.0), join(&|v| v.1))
        };
        f.push(taps(&[11.0, 19.0, 31.0, 43.0, 59.0], 0.3 * t.room));
        f.push(taps(&[67.0, 97.0, 139.0, 181.0, 241.0, 313.0], 0.45 * t.room));
        f.push(format!("volume={:.3}", 1.0 - 0.3 * t.room));
    }
    if t.echo > 0.0 {
        let every = if t.echo_every > 0.0 { t.echo_every.max(0.05) } else { 0.3 } * 1000.0;
        let times: Vec<String> = (1..=5).map(|i| (every * i as f32).to_string()).collect();
        let parts: Vec<String> = (1..=5).map(|i| format!("{:.5}", (0.65 * t.echo).powi(i))).collect();
        f.push(format!("aecho=1:1:{}:{}", times.join("|"), parts.join("|")));
    }
    // What was made louder stays below the top.
    f.push("alimiter=limit=0.97:level=0".into());
    format!(",{}", f.join(","))
}

/// Joins `[a0]`, `[a1]`... into `[mix]`. Sounds with a duck above 0 go down while the rest are heard.
fn mix(ducks: &[f32]) -> String {
    let (low, rest): (Vec<usize>, Vec<usize>) = (0..ducks.len()).partition(|n| ducks[*n] > 0.0);
    let join = |list: &[String]| format!("{}amix=inputs={}:normalize=0", list.concat(), list.len());
    let names = |list: &[usize]| list.iter().map(|n| format!("[a{n}]")).collect::<Vec<_>>();
    // apad fills silence to the end, so the length is set by `-t` on the output.
    if low.is_empty() || rest.is_empty() {
        return format!("{},apad[mix]", join(&names(&(0..ducks.len()).collect::<Vec<_>>())));
    }
    const SAME: &str = "aformat=sample_fmts=fltp:sample_rates=48000:channel_layouts=stereo";
    let keys: String = low.iter().map(|n| format!("[k{n}]")).collect();
    let mut graph = format!("{},{SAME},asplit={}[speech]{keys}", join(&names(&rest)), low.len() + 1);
    let mut all = vec!["[speech]".to_string()];
    for n in low {
        let ratio = 1.0 + 19.0 * ducks[n].min(1.0).powi(2);
        graph += &format!(
            ";[k{n}]apad[p{n}];[a{n}]{SAME}[b{n}];[b{n}][p{n}]sidechaincompress=\
             threshold=0.01:ratio={ratio:.2}:attack=40:release=600:knee=4[d{n}]"
        );
        all.push(format!("[d{n}]"));
    }
    format!("{graph};{},apad[mix]", join(&all))
}

/// An animated volume as an ffmpeg expression of `t`, which counts from `begin`.
fn level(track: &Track, begin: f32) -> String {
    let (Some(first), Some(last)) = (track.keys.first(), track.keys.last()) else {
        return track.value.max(0.0).to_string();
    };
    let at = |t: f32| t - begin;
    let value = |t: f32| track.at(t).clamp(0.0, 4.0);
    let mut parts = vec![format!("lt(t,{})*{}", at(first.t), value(first.t))];
    for pair in track.keys.windows(2) {
        let steps = match pair[0].ease {
            Ease::Linear => 1,
            Ease::Hold => {
                parts.push(format!("gte(t,{})*lt(t,{})*{}", at(pair[0].t), at(pair[1].t), value(pair[0].t)));
                continue;
            }
            // A curve as short straight lines.
            _ => 8,
        };
        let length = (pair[1].t - pair[0].t) / steps as f32;
        for i in 0..steps {
            let (a, b) = (pair[0].t + length * i as f32, pair[0].t + length * (i + 1) as f32);
            let (va, vb) = (value(a), value(b));
            let (a, b) = (at(a), at(b));
            parts.push(format!("gte(t,{a})*lt(t,{b})*({va}+({vb}-{va})*(t-{a})/{length})"));
        }
    }
    parts.push(format!("gte(t,{})*{}", at(last.t), value(last.t)));
    format!("({})", parts.join("+"))
}

/// Parts of a file louder than `level` (0 to 1), in seconds. Pauses up to `pause` seconds are kept.
pub fn sounding(peaks: &[f32], level: f32, pause: f32) -> Vec<[f32; 2]> {
    // A little before and after, so that words are not clipped.
    const MARGIN: f32 = 0.08;
    let mut out: Vec<[f32; 2]> = Vec::new();
    for (i, _) in peaks.iter().enumerate().filter(|(_, p)| **p >= level) {
        let t = i as f32 / PEAKS_PER_SECOND as f32;
        match out.last_mut() {
            Some(last) if t - MARGIN - last[1] <= pause => last[1] = t + MARGIN,
            _ => out.push([(t - MARGIN).max(0.0), t + MARGIN]),
        }
    }
    out
}

/// The parts of a layer with sound, in project seconds, for cutting out the silences.
pub fn spoken(layer: &Layer, peaks: &[f32], level: f32, pause: f32) -> Vec<[f32; 2]> {
    if !layer.is_media() {
        return Vec::new();
    }
    let place = |s: f32| layer.place(s).unwrap_or(layer.start);
    sounding(peaks, level, pause)
        .into_iter()
        .map(|[a, b]| [place(a).min(place(b)), place(a).max(place(b))])
        .filter(|[a, b]| *b > layer.start && *a < layer.end)
        .collect()
}

/// An ffmpeg that writes the mix from `from` seconds as 16-bit stereo to its output.
pub fn playback(p: &Project, base: &Path, from: f32, rate: u32) -> Result<Option<Command>, String> {
    let mut command = media::tool("ffmpeg");
    command.args(["-v", "quiet", "-nostdin"]);
    let Some(graph) = add_inputs(&mut command, p, base, from, 0)? else { return Ok(None) };
    command.args(["-filter_complex", &graph, "-map", "[mix]", "-t", &(p.duration - from).max(0.0).to_string()]).args([
        "-f",
        "s16le",
        "-ac",
        "2",
        "-ar",
        &rate.to_string(),
        "pipe:1",
    ]);
    Ok(Some(command))
}

/// Peak loudness (0 to 1) of a file, `PEAKS_PER_SECOND` values for each second.
pub fn waveform(path: &Path) -> Result<Vec<f32>, String> {
    const RATE: usize = 8000;
    if !path.is_file() {
        return Err("file not found".into());
    }
    let out = media::tool("ffmpeg")
        .args(["-v", "quiet", "-nostdin", "-protocol_whitelist", "file,pipe", "-i"])
        .arg(media::input(path))
        // At most as much as a project can use at the highest speed.
        .args(["-vn", "-t", "2400", "-ac", "1", "-ar", &RATE.to_string(), "-f", "s16le", "pipe:1"])
        .output()
        .map_err(|e| e.to_string())?;
    let samples: Vec<i16> = out.stdout.chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]])).collect();
    Ok(samples
        .chunks(RATE / PEAKS_PER_SECOND)
        .map(|c| c.iter().map(|s| s.unsigned_abs()).max().unwrap_or(0) as f32 / 32768.0)
        .collect())
}

pub const PEAKS_PER_SECOND: usize = 50;
