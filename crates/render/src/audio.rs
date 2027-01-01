//! The sound of a project as one ffmpeg mix, used by export and by playback.
use crate::{media, resolve};
use std::path::Path;
use std::process::Command;
use studio_core::{Content, Project};

/// Adds an input for every layer heard after `from` seconds, numbered from `first`.
/// Returns the filter graph that mixes them into `[mix]`, or None if there is no sound.
pub fn add_inputs(
    command: &mut Command,
    p: &Project,
    base: &Path,
    from: f32,
    first: usize,
) -> Result<Option<String>, String> {
    let mut filters = Vec::new();
    for l in &p.layers {
        let end = l.end.min(p.duration);
        let begin = l.start.max(from);
        let (Content::Audio { path, volume, .. } | Content::Video { path, volume, .. }) = &l.content else {
            continue;
        };
        if !l.visible || *volume <= 0.0 || end - begin < 0.01 {
            continue;
        }
        let file = resolve(base, path);
        if !media::probe(&file)?.has_audio {
            continue;
        }
        command
            .args(["-protocol_whitelist", "file,pipe", "-ss", &l.source_time(begin).unwrap_or(0.0).to_string()])
            .args(["-t", &((end - begin) * l.speed).to_string(), "-i"])
            .arg(media::input(&file));
        let n = filters.len();
        // atempo changes speed without changing pitch; one step reaches no lower than 0.5.
        let tempo =
            if l.speed < 0.5 { format!("atempo=0.5,atempo={}", l.speed * 2.0) } else { format!("atempo={}", l.speed) };
        let mut gain = volume.min(4.0).to_string();
        if l.fade_in > 0.0 {
            gain = format!("{gain}*min(1,(t+{})/{})", begin - l.start, l.fade_in);
        }
        if l.fade_out > 0.0 {
            gain = format!("{gain}*max(0,min(1,({}-t)/{}))", l.end - begin, l.fade_out);
        }
        let delay = ((begin - from) * 1000.0).round() as u64;
        filters.push(format!(
            "[{}:a]asetpts=PTS-STARTPTS,{tempo},volume='{gain}':eval=frame,adelay={delay}:all=1[a{n}]",
            first + n
        ));
    }
    if filters.is_empty() {
        return Ok(None);
    }
    let inputs: String = (0..filters.len()).map(|n| format!("[a{n}]")).collect();
    // apad fills silence to the end, so the length is set by `-t` on the output.
    Ok(Some(format!("{};{inputs}amix=inputs={}:normalize=0,apad[mix]", filters.join(";"), filters.len())))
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
