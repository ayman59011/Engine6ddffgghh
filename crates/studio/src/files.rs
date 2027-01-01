//! Fills in what a command that adds a media file leaves out, from the file itself.
use crate::facts::{read, Facts};
use std::path::Path;
use studio_core::*;

/// Scale at which a picture just fits inside the canvas.
pub fn fit(p: &Project, f: Facts) -> f32 {
    (p.width as f32 / f.width.max(1) as f32).min(p.height as f32 / f.height.max(1) as f32)
}

/// Gives added clips their real length, makes them fit the canvas, and makes the project long enough.
pub fn complete(p: &Project, base: &Path, commands: Vec<Command>) -> Vec<Command> {
    let mut now = p.clone();
    let mut out = Vec::new();
    for mut command in commands {
        if let Command::AddLayer { layer } = &mut command {
            let file = match &layer.content {
                Content::Video { path, offset, .. } | Content::Audio { path, offset, .. } => Some((path, *offset)),
                Content::Image { path } => Some((path, 0.0)),
                _ => None,
            };
            // A file that cannot be read is reported when the command or the preview runs.
            if let Some((facts, offset)) = file.and_then(|(path, o)| Some((read(&base.join(path)).ok()?, o))) {
                let start = layer.start.unwrap_or(0.0);
                if layer.end.is_none() && facts.seconds > offset {
                    layer.end = Some((start + facts.seconds - offset).min(MAX_SECONDS));
                }
                let picture = matches!(layer.content, Content::Image { .. });
                let scale = fit(&now, facts);
                if layer.scale.is_none() && facts.width > 0 && (!picture || scale < 1.0) {
                    layer.scale = Some(scale);
                }
            }
            if let Some(end) = layer.end.filter(|e| *e > now.duration) {
                out.push(duration(end));
            }
        }
        // A command that fails is left for the real edit to report.
        let _ = apply(&mut now, command.clone());
        out.push(command);
    }
    out
}

pub fn duration(seconds: f32) -> Command {
    let duration = Some(seconds.min(MAX_SECONDS));
    Command::SetCanvas { name: None, width: None, height: None, fps: None, duration, background: None }
}
