//! Measures what the graphics card is good for on this computer.
use crate::{gpu, hardware_encoder, media, Renderer};
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::process::Stdio;
use std::time::Instant;
use studio_core::*;

/// Milliseconds for each frame by the processor, and by the card where it can do it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Speed {
    /// The name of the card, or empty if there is none that can be used.
    pub card: String,
    /// Effects and layers.
    pub drawing: (f32, Option<f32>),
    /// Decoding a 4K video.
    pub reading: (f32, Option<f32>),
    /// Encoding an MP4.
    pub writing: (f32, Option<f32>),
}

/// Whether the card is clearly faster.
fn better((own, card): (f32, Option<f32>)) -> bool {
    card.is_some_and(|c| c > 0.0 && c < own * 0.8)
}

impl Speed {
    /// Measures in `folder`, which is for its own files. Takes some seconds.
    pub fn measure(folder: &Path) -> Result<Self, String> {
        std::fs::create_dir_all(folder).map_err(|e| e.to_string())?;
        let card = gpu::name();
        let mut speed = Self { card: card.clone().unwrap_or_default(), ..Self::default() };
        gpu::want(false);
        speed.drawing.0 = drawing(folder)?;
        if card.is_some() {
            gpu::want(true);
            speed.drawing.1 = drawing(folder).ok().filter(|_| gpu::trouble().is_none());
            gpu::want(false);
        }
        if media::available() {
            let video = folder.join("large.mp4");
            let source = ["-f", "lavfi", "-i", "testsrc2=s=3840x2160:r=30:d=1,noise=alls=10:allf=t"];
            let quick = ["-c:v", "libx264", "-preset", "ultrafast", "-b:v", "40M", "-pix_fmt", "yuv420p", "-y"];
            if run(media::tool("ffmpeg").args(source).args(quick).arg(&video)).is_some() {
                let read = |way: &[&str]| {
                    let mut c = media::tool("ffmpeg");
                    c.args(way).arg("-i").arg(&video);
                    run(c.args(["-vf", "scale=1920:1080", "-pix_fmt", "rgba", "-f", "rawvideo", "-y"]).arg(NOWHERE))
                };
                speed.reading = (read(&[]).unwrap_or(0.0) / 30.0, read(&media::CARD).map(|ms| ms / 30.0));
            }
            let write = |way: &[&str]| {
                let source = ["-f", "lavfi", "-i", "testsrc2=s=1920x1080:r=30:d=2"];
                run(media::tool("ffmpeg").args(source).args(way).args(["-pix_fmt", "yuv420p", "-f", "null", "-"]))
            };
            let own = ["-c:v", "libx264", "-preset", "medium", "-crf", "22"];
            let card = hardware_encoder().and_then(|e| write(&["-c:v", e]));
            speed.writing = (write(&own).unwrap_or(0.0) / 60.0, card.map(|ms| ms / 60.0));
            let _ = std::fs::remove_file(video);
        }
        Ok(speed)
    }

    /// Uses the card for what it is faster at.
    pub fn follow(&self) {
        gpu::want(better(self.drawing));
        media::read_on_card(better(self.reading));
    }

    /// Whether anything is given to the card.
    pub fn helps(&self) -> bool {
        better(self.drawing) || better(self.reading)
    }
}

const NOWHERE: &str = if cfg!(windows) { "NUL" } else { "/dev/null" };

/// Milliseconds that a program takes, or None if it fails.
fn run(command: &mut std::process::Command) -> Option<f32> {
    let start = Instant::now();
    let status = command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status().ok()?;
    status.success().then(|| start.elapsed().as_secs_f32() * 1000.0)
}

/// Milliseconds for a frame with effects and turned layers.
fn drawing(folder: &Path) -> Result<f32, String> {
    let file = folder.join("picture.png");
    let picture = image::RgbImage::from_fn(1920, 1080, |x, y| {
        image::Rgb([(x / 8) as u8, (y / 5) as u8, if (x / 120 + y / 120) % 2 == 0 { 250 } else { 30 }])
    });
    picture.save(&file).map_err(|e| e.to_string())?;
    let mut p = Project { width: 1920, height: 1080, duration: 5.0, ..Project::default() };
    for (scale, turn) in [(1.0, 0.0), (0.8, 12.0), (0.6, -20.0)] {
        let content = Content::Image { path: file.to_string_lossy().into_owned() };
        let layer = LayerSpec { content, scale: Some(scale), start: Some(0.0), end: Some(5.0), ..LayerSpec::default() };
        let id = apply(&mut p, Command::AddLayer { layer })?.unwrap_or(0);
        apply(&mut p, Command::Set { id, prop: Prop::Rotation, value: turn })?;
    }
    let id = p.layers[0].id;
    let mut r = Renderer::new(folder);
    let mut frame = |i: usize| {
        // Different each time, as in a video, so that nothing is kept from the frame before.
        let amount = 0.1 + i as f32 * 0.01;
        let effects = vec![Effect::Contrast { amount }, Effect::Glow { radius: 20.0, amount: 0.5 }];
        apply(&mut p, Command::SetEffects { id, effects })?;
        r.frame(&p, 0.0, 1.0).map(drop)
    };
    frame(0)?;
    frame(1)?;
    let start = Instant::now();
    (2..8).try_for_each(&mut frame)?;
    Ok(start.elapsed().as_secs_f32() * 1000.0 / 6.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_measures_and_decides_for_what_is_clearly_faster() {
        assert!(better((10.0, Some(7.0))) && !better((10.0, Some(9.0))) && !better((10.0, None)));
        let dir = std::env::temp_dir().join(format!("studio-speed-{}", std::process::id()));
        let speed = Speed::measure(&dir).unwrap();
        println!("{speed:?}");
        assert!(speed.drawing.0 > 0.0 && speed.card.is_empty() == speed.drawing.1.is_none());
        assert!(!media::available() || (speed.reading.0 > 0.0 && speed.writing.0 > 0.0));
        let _ = std::fs::remove_dir_all(dir);
    }
}
