//! New versions of a clip's file, kept in the `edited` folder beside the project.
use std::path::{Path, PathBuf};
use studio_core::{Command, Content, Cutout, Layer, Project, Skin};
use studio_render::cutout::{self, Find};
use studio_render::remove::{self, Mark};
use studio_render::{enlarge, media, steady};

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    /// Without the shake, smoothed this much.
    Steady(u32),
    /// Where its people are, to take out what is behind them, or to blur it this much.
    People(f32),
    /// Where its skin is, to retouch it.
    Skin,
    /// Without the thing that is marked as it is at this second of the project.
    Without(Mark, f32),
    /// Larger and clearer.
    Larger(enlarge::Way),
}

/// The seconds of its file, `length` seconds long, that are worked on for a layer.
fn worked(l: &Layer, length: f32, larger: bool) -> (f32, f32) {
    let (a, b) = span(l, length);
    // A little more on both sides, so that the clip can still be stretched; less where every frame is slow.
    let more = if larger { 0.5 } else { 2.0 };
    ((a - more).max(0.0), (b + more).min(length))
}

/// How long enlarging a clip of a video takes, by what was measured of this computer and the video.
pub fn time_to_enlarge(l: &Layer, (w, h, length): (u32, u32, f32), (speed, rate): (f32, f32)) -> f32 {
    let (from, to) = worked(l, length, true);
    enlarge::seconds(speed, w, h, (to - from) * rate)
}

/// A finished file with seconds `from` to `to` of `of`.
pub struct Made {
    kind: Kind,
    of: PathBuf,
    path: PathBuf,
    from: f32,
    to: f32,
    /// Seconds in the whole of `of`.
    length: f32,
}

/// The part of its file, `length` seconds long, that a layer plays.
pub fn span(l: &Layer, length: f32) -> (f32, f32) {
    // After the end of the file its last frame stays.
    let at = |t| l.source_time(t).unwrap_or(0.0).min(length);
    let (a, b) = (at(l.start), at(l.end));
    (a.min(b), a.max(b))
}

/// Whether a layer plays a part of its video that its cut-out or skin, which has seconds `from` to `to`,
/// does not have. The video is `length` seconds long.
pub fn cut_short(l: &Layer, (from, to): (f32, f32), length: f32) -> bool {
    let (a, b) = span(l, length);
    matches!(l.content, Content::Video { .. }) && (a < from - 0.1 || b > to + 0.1)
}

impl Made {
    /// The command that gives it to the layer, or None if the layer now plays something else.
    pub fn replace(&self, l: &Layer, base: &Path) -> Option<Command> {
        let (Content::Video { path, .. } | Content::Image { path }) = &l.content else { return None };
        let (a, b) = span(l, self.length);
        if base.join(path) != self.of || a < self.from - 0.01 || b > self.to + 0.01 {
            return None;
        }
        let path = self.path.strip_prefix(base).unwrap_or(&self.path).to_string_lossy().into_owned();
        Some(match &self.kind {
            Kind::Steady(_) | Kind::Without(..) => Command::Relink { id: l.id, path, skipped: self.from, larger: 1.0 },
            Kind::Larger(way) => Command::Relink { id: l.id, path, skipped: self.from, larger: way.by as f32 },
            Kind::Skin => {
                let before = l.skin.clone();
                let usual = || Skin {
                    path: String::new(),
                    from: 0.0,
                    to: 0.0,
                    smooth: Skin::smooth(),
                    even: Skin::even(),
                    light: Skin::light(),
                };
                let skin = Skin { path, from: self.from, to: self.to, ..before.unwrap_or_else(usual) };
                Command::SetSkin { id: l.id, skin: Some(skin) }
            }
            Kind::People(blur) => {
                let cutout = Cutout {
                    path,
                    from: self.from,
                    to: self.to,
                    blur: *blur,
                    edge: l.cutout.as_ref().map_or(0.0, |c| c.edge),
                };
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
        Content::Image { path } if !matches!(kind, Kind::Steady(_)) => (path, true),
        _ if !matches!(kind, Kind::Steady(_)) => {
            return Err("only a picture or video can be worked on like this".into())
        }
        _ => return Err("only a video can be worked on like this".into()),
    };
    let of = base.join(path);
    let (mut from, mut to, mut length) = (0.0, 0.0, f32::INFINITY);
    if !picture {
        let info = media::probe(&of)?;
        if info.duration > 0.0 {
            length = info.duration;
        }
        (from, to) = worked(l, length, matches!(kind, Kind::Larger(_)));
        if to - from < 0.1 {
            return Err("this clip is too short".into());
        }
    }
    let folder = base.join("edited");
    let stem = of.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    let (word, kind_of_file) = match &kind {
        Kind::Steady(_) => ("steady", "mp4"),
        Kind::People(_) => ("people", if picture { "png" } else { "mp4" }),
        Kind::Skin => ("skin", if picture { "png" } else { "mp4" }),
        Kind::Without(..) => ("without", if picture { "png" } else { "mp4" }),
        Kind::Larger(_) => ("larger", if picture { "png" } else { "mp4" }),
    };
    let name = |n: u32| folder.join(format!("{stem} {word} {n}.{kind_of_file}"));
    let out = (1..).map(name).find(|p| !p.exists()).ok_or("no free name")?;
    match &kind {
        Kind::Steady(smooth) => steady::steady(&of, from, to, *smooth, &out, tell)?,
        Kind::Without(mark, _) if picture => remove::picture(&of, mark, &out, tell)?,
        Kind::Without(mark, time) => {
            let at = l.source_time(*time).filter(|_| *time >= l.start && *time < l.end);
            let at = at.ok_or("the marked moment must be inside the clip")?.min(length);
            remove::video(&of, (from, to), at, mark, &out, tell)?;
        }
        Kind::Larger(way) if picture => enlarge::picture(&of, *way, &out, tell)?,
        Kind::Larger(way) => enlarge::video(&of, (from, to), *way, &out, tell)?,
        Kind::People(_) if picture => cutout::picture(&of, Find::People, &out)?,
        Kind::People(_) => cutout::video(&of, Find::People, (from, to), &out, tell)?,
        Kind::Skin if picture => cutout::picture(&of, Find::Skin, &out)?,
        Kind::Skin => cutout::video(&of, Find::Skin, (from, to), &out, tell)?,
    }
    Ok(Made { kind, of, path: out, from, to, length })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_finished_file_goes_to_a_clip_that_it_covers() {
        let layer: Layer = serde_json::from_value(serde_json::json!({
            "id": 1, "name": "a", "start": 0.0, "end": 4.0,
            "content": { "type": "video", "path": "a.mp4", "offset": 5.0 },
        }))
        .unwrap();
        let base = Path::new("/p");
        let made = |to, length| Made {
            kind: Kind::People(0.0),
            of: base.join("a.mp4"),
            path: base.join("edited/a.mp4"),
            from: 3.0,
            to,
            length,
        };
        let cutout = |m: Made| match m.replace(&layer, base) {
            Some(Command::SetCutout { cutout: Some(c), .. }) => Some(c),
            _ => None,
        };
        assert!(cutout(made(11.0, 60.0)).is_some());
        assert!(cutout(made(8.0, 60.0)).is_none(), "seconds 8 to 9 are missing");
        // The file ends before the clip does.
        let c = cutout(made(8.0, 8.0)).unwrap();
        assert!(c.path.ends_with("a.mp4") && !c.path.starts_with('/'));
        let whole = (c.from, c.to);
        assert!(!cut_short(&layer, whole, 8.0) && cut_short(&layer, whole, 60.0));
    }
}
