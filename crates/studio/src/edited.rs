//! New versions of a clip's file, kept in the `edited` folder beside the project.
use std::path::{Path, PathBuf};
use studio_core::{Command, Content, Cutout, Layer, Project};
use studio_render::{cutout, media, steady};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    /// Without the shake, smoothed this much.
    Steady(u32),
    /// Where its people are, to take out what is behind them, or to blur it this much.
    People(f32),
}

/// A finished file with seconds `from` to `to` of `of`.
pub struct Made {
    kind: Kind,
    of: PathBuf,
    path: PathBuf,
    from: f32,
    to: f32,
}

/// The part of its file that a layer plays.
fn span(l: &Layer) -> (f32, f32) {
    let at = |t| l.source_time(t).unwrap_or(0.0);
    let (a, b) = (at(l.start), at(l.end));
    (a.min(b), a.max(b))
}

impl Made {
    /// The command that gives it to the layer, or None if the layer now plays something else.
    pub fn replace(&self, l: &Layer, base: &Path) -> Option<Command> {
        let (Content::Video { path, .. } | Content::Image { path }) = &l.content else { return None };
        let (a, b) = span(l);
        if base.join(path) != self.of || a < self.from - 0.01 || b > self.to + 0.01 {
            return None;
        }
        let path = self.path.strip_prefix(base).unwrap_or(&self.path).to_string_lossy().into_owned();
        Some(match self.kind {
            Kind::Steady(_) => Command::Relink { id: l.id, path, skipped: self.from },
            Kind::People(blur) => {
                let cutout = Cutout { path, from: self.from, to: self.to, blur, edge: 0.0 };
                Command::SetCutout { id: l.id, cutout: Some(cutout) }
            }
        })
    }
}

/// Makes the new file. `tell` gets the part done, 0 to 1, and stops the work by returning false.
pub fn make(p: &Project, base: &Path, id: u64, kind: Kind, tell: &mut dyn FnMut(f32) -> bool) -> Result<Made, String> {
    let l = p.layer(id).ok_or_else(|| format!("no layer {id}"))?;
    let (path, picture) = match &l.content {
        Content::Video { path, .. } => (path, false),
        Content::Image { path } if matches!(kind, Kind::People(_)) => (path, true),
        _ => return Err("only a video can be worked on like this".into()),
    };
    let of = base.join(path);
    let (mut from, mut to) = (0.0, 0.0);
    if !picture {
        let info = media::probe(&of)?;
        let (a, b) = span(l);
        // A little more on both sides, so that the clip can still be stretched.
        (from, to) = ((a - 2.0).max(0.0), b + 2.0);
        if info.duration > 0.0 {
            to = to.min(info.duration);
        }
        if to - from < 0.1 {
            return Err("this clip is too short".into());
        }
    }
    let folder = base.join("edited");
    let stem = of.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    let (word, kind_of_file) = match kind {
        Kind::Steady(_) => ("steady", "mp4"),
        Kind::People(_) => ("people", if picture { "png" } else { "mp4" }),
    };
    let name = |n: u32| folder.join(format!("{stem} {word} {n}.{kind_of_file}"));
    let out = (1..).map(name).find(|p| !p.exists()).ok_or("no free name")?;
    match kind {
        Kind::Steady(smooth) => steady::steady(&of, from, to, smooth, &out, tell)?,
        Kind::People(_) if picture => cutout::picture(&of, &out)?,
        Kind::People(_) => cutout::video(&of, from, to, &out, tell)?,
    }
    Ok(Made { kind, of, path: out, from, to })
}
