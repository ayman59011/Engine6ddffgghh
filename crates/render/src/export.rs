use crate::{audio, media, Renderer};
use image::codecs::gif::{GifEncoder, Repeat};
use std::io::{Read, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use studio_core::Project;
use tiny_skia::Pixmap;

#[derive(Clone, Copy, Debug)]
pub struct Options {
    /// Output pixels for each canvas pixel.
    pub scale: f32,
    /// 0 keeps the project's rate.
    pub fps: u32,
    /// 0 (small file) to 1 (best picture).
    pub quality: f32,
    /// For .png: the moment to save.
    pub at: f32,
    /// Encode on the graphics card where that works.
    pub hardware: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self { scale: 1.0, fps: 0, quality: 0.6, at: 0.0, hardware: false }
    }
}

/// The graphics card encoder that works on this computer, found by trying each one.
pub fn hardware_encoder() -> Option<&'static str> {
    static FOUND: std::sync::OnceLock<Option<&str>> = std::sync::OnceLock::new();
    *FOUND.get_or_init(|| {
        ["h264_nvenc", "h264_qsv", "h264_amf"].into_iter().find(|name| {
            media::tool("ffmpeg")
                .args(["-v", "quiet", "-nostdin", "-f", "lavfi", "-i", "color=black:s=640x360:r=30:d=0.2"])
                .args(["-c:v", name, "-f", "null", "-"])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .is_ok_and(|s| s.success())
        })
    })
}

/// Writes the open page to `out` as .mp4, .gif, .png, .mp3 or .wav, or every page as .pdf.
/// `progress` gets 0 to 1 and returns false to cancel. The file appears only when complete.
pub fn export(
    p: &Project,
    base: &Path,
    out: &Path,
    options: Options,
    progress: &mut dyn FnMut(f32) -> bool,
) -> Result<(), String> {
    let mut project = p.clone();
    if options.fps > 0 {
        project.fps = options.fps.min(120);
    }
    let p = &project;
    let zoom = options.scale.clamp(0.05, 4.0);
    let kind = out.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    if kind == "pdf" {
        return crate::export_pdf(p, base, &p.page_ids(), true, out, progress);
    }
    let part = out.with_extension(format!("part.{kind}"));
    let mut renderer = Renderer::new(base);
    let result = match kind.as_str() {
        "png" => renderer.frame(p, options.at, zoom).and_then(|f| f.save_png(&part).map_err(|e| e.to_string())),
        "gif" => gif(&mut renderer, p, &part, zoom, progress),
        "mp4" => mp4(&mut renderer, p, base, &part, &options, progress),
        "mp3" | "wav" => sound(p, base, &part, progress),
        _ => return Err("export to .mp4, .gif, .png, .pdf, .mp3 or .wav".into()),
    }
    .and_then(|_| std::fs::rename(&part, out).map_err(|e| e.to_string()));
    if result.is_err() {
        media::discard(&part);
    }
    result
}

/// Only the sound of the project.
fn sound(p: &Project, base: &Path, out: &Path, progress: &mut dyn FnMut(f32) -> bool) -> Result<(), String> {
    let mut command = media::tool("ffmpeg");
    command.args(["-v", "error", "-nostdin", "-y"]);
    let graph = audio::add_inputs(&mut command, p, base, 0.0, 0)?.ok_or("this project has no sound")?;
    let done = command
        .args(["-filter_complex", &graph, "-map", "[mix]", "-b:a", "192k", "-t", &p.duration.to_string()])
        .arg(media::input(out))
        .output()
        .map_err(|e| format!("sound export needs ffmpeg installed ({e})"))?;
    progress(1.0);
    if done.status.success() {
        Ok(())
    } else {
        Err(format!("ffmpeg: {}", String::from_utf8_lossy(&done.stderr).trim()))
    }
}

/// Without transparency, against black, as video has none.
pub(crate) fn opaque(mut pix: Pixmap) -> Pixmap {
    pix.data_mut().as_chunks_mut::<4>().0.iter_mut().for_each(|px| px[3] = 255);
    pix
}

fn frame(r: &mut Renderer, p: &Project, i: u32, zoom: f32) -> Result<Pixmap, String> {
    r.frame(p, i as f32 / p.fps as f32, zoom).map(opaque)
}

fn gif(
    r: &mut Renderer,
    p: &Project,
    out: &Path,
    zoom: f32,
    progress: &mut dyn FnMut(f32) -> bool,
) -> Result<(), String> {
    let file = std::fs::File::create(out).map_err(|e| e.to_string())?;
    let mut encoder = GifEncoder::new_with_speed(std::io::BufWriter::new(file), 10);
    encoder.set_repeat(Repeat::Infinite).map_err(|e| e.to_string())?;
    let total = p.frame_count();
    for i in 0..total {
        let pix = frame(r, p, i, zoom)?;
        let (w, h) = (pix.width(), pix.height());
        let buffer = image::RgbaImage::from_raw(w, h, pix.take()).ok_or("bad frame")?;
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
    options: &Options,
    progress: &mut dyn FnMut(f32) -> bool,
) -> Result<(), String> {
    let zoom = options.scale.clamp(0.05, 4.0);
    // The first frame gives the exact size.
    let mut first = Some(frame(r, p, 0, zoom)?);
    let size = first.as_ref().map_or((0, 0), |f| (f.width(), f.height()));
    let mut draw = |i| first.take().map_or_else(|| frame(r, p, i, zoom), Ok);
    encode(size, p.fps, p.frame_count(), options, out, &mut draw, progress, |command| {
        audio::add_inputs(command, p, base, 0.0, 1)
    })
}

/// Writes `total` frames of this size, each given by `draw`, to an .mp4 with the sound that `sound` adds
/// from the second input on.
#[allow(clippy::too_many_arguments)]
pub(crate) fn encode(
    size: (u32, u32),
    fps: u32,
    total: u32,
    options: &Options,
    out: &Path,
    draw: &mut dyn FnMut(u32) -> Result<Pixmap, String>,
    progress: &mut dyn FnMut(f32) -> bool,
    sound: impl FnOnce(&mut Command) -> Result<Option<String>, String>,
) -> Result<(), String> {
    let mut command = media::tool("ffmpeg");
    command.args(["-v", "error", "-y", "-f", "rawvideo", "-pix_fmt", "rgba"]).args([
        "-s",
        &format!("{}x{}", size.0, size.1),
        "-r",
        &fps.to_string(),
        "-i",
        "pipe:0",
    ]);

    // Lower numbers look better: 31 is a small file, 16 cannot be told from the original.
    let level = (31.0 - options.quality.clamp(0.0, 1.0) * 15.0).round().to_string();
    let encoder = match hardware_encoder().filter(|_| options.hardware) {
        Some("h264_nvenc") => vec!["-c:v", "h264_nvenc", "-rc", "vbr", "-cq", &level, "-b:v", "0"],
        Some("h264_qsv") => vec!["-c:v", "h264_qsv", "-global_quality", &level],
        Some("h264_amf") => vec!["-c:v", "h264_amf", "-rc", "cqp", "-qp_i", &level, "-qp_p", &level],
        _ => vec!["-c:v", "libx264", "-preset", "medium", "-crf", &level],
    };
    let sound = sound(&mut command)?;
    command.args(["-map", "0:v"]);
    if let Some(graph) = sound {
        command.args(["-filter_complex", &graph, "-map", "[mix]", "-c:a", "aac", "-b:a", "192k"]);
    }
    command
        // H.264 needs even sides.
        .args(["-vf", "pad=ceil(iw/2)*2:ceil(ih/2)*2"])
        .args(encoder)
        .args(["-pix_fmt", "yuv420p", "-movflags", "+faststart", "-t", &(total as f32 / fps as f32).to_string()])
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
    // Written on another thread, so that the next frame is drawn while ffmpeg reads this one.
    let (send, receive) = std::sync::mpsc::sync_channel::<Pixmap>(3);
    let writer = std::thread::spawn(move || {
        // A write error means ffmpeg stopped; its message is reported below.
        for pix in receive {
            if stdin.write_all(pix.data()).is_err() {
                break;
            }
        }
    });
    let mut failed = None;
    for i in 0..total {
        match draw(i) {
            Ok(pix) => {
                if send.send(pix).is_err() {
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
    drop(send);
    let _ = writer.join();
    let status = child.wait().map_err(|e| e.to_string())?;
    let message = errors.join().unwrap_or_default();
    match failed {
        Some(e) => Err(e),
        None if !status.success() => Err(format!("ffmpeg: {}", message.trim())),
        None => Ok(()),
    }
}
