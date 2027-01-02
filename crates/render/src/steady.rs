//! Takes the shake of a hand-held camera out of a video, as a new file.
use crate::media;
use std::io::{BufRead, BufReader, Read};
use std::path::Path;
use std::process::{Command, Stdio};

/// How much of the camera's own movement is smoothed away.
pub const LIGHT: u32 = 10;
pub const USUAL: u32 = 25;
pub const STRONG: u32 = 60;

/// Writes seconds `from` to `to` of `file` to the MP4 `out` without the shake.
/// `tell` gets the part done, 0 to 1, and stops the work by returning false.
pub fn steady(
    file: &Path,
    from: f32,
    to: f32,
    smooth: u32,
    out: &Path,
    tell: &mut dyn FnMut(f32) -> bool,
) -> Result<(), String> {
    let text = |e: std::io::Error| e.to_string();
    let file = std::path::absolute(file).map_err(text)?;
    let out = std::path::absolute(out).map_err(text)?;
    let length = to - from;
    // ffmpeg works inside this folder, so that no path has to be written into a filter.
    let folder = std::env::temp_dir()
        .join(format!("motion-studio-steady-{}", out.file_stem().unwrap_or_default().to_string_lossy()));
    std::fs::create_dir_all(&folder).map_err(text)?;
    std::fs::create_dir_all(out.parent().ok_or("no folder")?).map_err(text)?;
    let part = out.with_extension("part.mp4");
    let pass = |filter: &str, output: &[&std::ffi::OsStr]| {
        let mut c = media::tool("ffmpeg");
        c.current_dir(&folder)
            .args(["-v", "error", "-nostdin", "-y", "-progress", "pipe:1", "-protocol_whitelist", "file,pipe"])
            .args(["-ss", &from.to_string(), "-t", &(to - from).to_string(), "-i"])
            .arg(media::input(&file))
            .args(["-vf", filter])
            .args(output);
        c
    };
    // ffmpeg's own count can step back, or stop short of the end.
    let mut most = 0.0f32;
    let mut tell = |p: f32| {
        most = most.max(p);
        tell(most)
    };
    let mut half = |command, from: f32| {
        follow(command, length, &mut |p| tell(from + p * 0.5))?;
        if tell(from + 0.5) {
            Ok(())
        } else {
            Err("cancelled".to_string())
        }
    };
    let result = (|| {
        let look = "vidstabdetect=shakiness=7:accuracy=15:result=moves.trf";
        let none = ["-an", "-f", "null", "-"].map(std::ffi::OsStr::new);
        half(pass(look, &none), 0.0)?;
        // The picture grows just enough to hide the edges that the correction bares.
        let fix = format!(
            "vidstabtransform=input=moves.trf:smoothing={smooth}:optzoom=1:interpol=bicubic,\
             pad=ceil(iw/2)*2:ceil(ih/2)*2"
        );
        let target = media::input(&part);
        let mut output: Vec<&std::ffi::OsStr> =
            ["-c:v", "libx264", "-preset", "fast", "-crf", "17", "-pix_fmt", "yuv420p"]
                .into_iter()
                .chain(media::AAC)
                .map(std::ffi::OsStr::new)
                .collect();
        output.push(&target);
        half(pass(&fix, &output), 0.5)?;
        std::fs::rename(&part, &out).map_err(text)
    })();
    media::discard(&part);
    let _ = std::fs::remove_dir_all(&folder);
    result
}

/// Runs an ffmpeg that reports its progress on its output.
pub(crate) fn follow(mut c: Command, seconds: f32, tell: &mut dyn FnMut(f32) -> bool) -> Result<(), String> {
    let mut child = c
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("video needs ffmpeg installed ({e})"))?;
    let mut stderr = child.stderr.take().ok_or("no error output")?;
    let errors = std::thread::spawn(move || {
        let mut s = String::new();
        let _ = stderr.read_to_string(&mut s);
        s
    });
    let mut stopped = false;
    for line in BufReader::new(child.stdout.take().ok_or("no output")?).lines().map_while(Result::ok) {
        let done = line.strip_prefix("out_time_us=").and_then(|t| t.parse::<f32>().ok());
        if done.is_some_and(|t| !tell((t / 1e6 / seconds).clamp(0.0, 1.0))) {
            stopped = true;
            let _ = child.kill();
            break;
        }
    }
    let status = child.wait().map_err(|e| e.to_string())?;
    let message = errors.join().unwrap_or_default();
    if stopped {
        return Err("cancelled".into());
    }
    if message.contains("No such filter") {
        return Err("this ffmpeg cannot take out shake".into());
    }
    if !status.success() {
        return Err(format!("ffmpeg: {}", message.trim()));
    }
    Ok(())
}
