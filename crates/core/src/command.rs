use crate::*;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
pub struct LayerSpec {
    pub content: Content,
    pub name: Option<String>,
    /// Seconds. Defaults to 0.
    pub start: Option<f32>,
    /// Seconds. Defaults to the end of the project.
    pub end: Option<f32>,
    /// Centre, in canvas pixels. Defaults to the middle of the canvas.
    pub x: Option<f32>,
    pub y: Option<f32>,
}

/// One edit. The window and AI apps change a project only through these.
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum Command {
    SetCanvas {
        name: Option<String>,
        width: Option<u32>,
        height: Option<u32>,
        fps: Option<u32>,
        duration: Option<f32>,
        background: Option<String>,
    },
    AddLayer {
        layer: LayerSpec,
    },
    UpdateLayer {
        id: u64,
        name: Option<String>,
        content: Option<Content>,
        start: Option<f32>,
        end: Option<f32>,
        visible: Option<bool>,
        blend: Option<Blend>,
    },
    /// Sets a fixed value and removes that property's animation.
    Set {
        id: u64,
        prop: Prop,
        value: f32,
    },
    Keyframe {
        id: u64,
        prop: Prop,
        /// Seconds on the project timeline.
        t: f32,
        value: f32,
        #[serde(default)]
        ease: Ease,
    },
    RemoveKeyframe {
        id: u64,
        prop: Prop,
        t: f32,
    },
    SetEffects {
        id: u64,
        effects: Vec<Effect>,
    },
    RemoveLayer {
        id: u64,
    },
    DuplicateLayer {
        id: u64,
    },
    /// Index 0 is the bottom.
    ReorderLayer {
        id: u64,
        index: usize,
    },
    /// Replaces the layers with a ready design. See `TEMPLATES`.
    Template {
        name: String,
        title: String,
    },
}

fn finite(v: f32, what: &str) -> Result<f32, String> {
    if v.is_finite() {
        Ok(v)
    } else {
        Err(format!("{what} must be a number"))
    }
}

fn check_color(c: &str) -> Result<(), String> {
    parse_color(c).map(|_| ()).ok_or_else(|| format!("'{c}' is not a #rrggbb or #rrggbbaa colour"))
}

/// `#rrggbb` or `#rrggbbaa` to RGBA.
pub fn parse_color(s: &str) -> Option<[u8; 4]> {
    let h = s.strip_prefix('#')?;
    if !(h.len() == 6 || h.len() == 8) || !h.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let mut out = [255u8; 4];
    for (i, slot) in out.iter_mut().enumerate().take(h.len() / 2) {
        *slot = u8::from_str_radix(&h[i * 2..i * 2 + 2], 16).ok()?;
    }
    Some(out)
}

fn check_content(c: &Content) -> Result<(), String> {
    let side = |v: f32| (1.0..=MAX_SIDE as f32 * 2.0).contains(&v);
    match c {
        Content::Rect { width, height, color, .. } | Content::Ellipse { width, height, color } => {
            if !side(*width) || !side(*height) {
                return Err("shape size is out of range".into());
            }
            check_color(color)
        }
        Content::Text { text, size, color } => {
            if !(1.0..=1000.0).contains(size) || text.len() > 5000 {
                return Err("text size must be 1 to 1000, and text at most 5000 bytes".into());
            }
            check_color(color)
        }
        Content::Image { path } => check_path(path),
        Content::Video { path, offset, volume } | Content::Audio { path, offset, volume } => {
            finite(*offset, "offset")?;
            finite(*volume, "volume")?;
            check_path(path)
        }
    }
}

/// Media must be local files: ffmpeg would otherwise open network addresses.
fn check_path(p: &str) -> Result<(), String> {
    if p.is_empty() || p.contains("://") {
        Err("media must be a local file path".into())
    } else {
        Ok(())
    }
}

fn index_of(p: &Project, id: u64) -> Result<usize, String> {
    p.layers.iter().position(|l| l.id == id).ok_or_else(|| format!("no layer with id {id}"))
}

fn check_times(start: f32, end: f32) -> Result<(), String> {
    if start.is_finite() && end.is_finite() && start >= 0.0 && end > start {
        Ok(())
    } else {
        Err("a layer needs 0 <= start < end".into())
    }
}

pub(crate) fn add_layer(p: &mut Project, spec: LayerSpec) -> Result<u64, String> {
    check_content(&spec.content)?;
    if p.layers.len() >= 500 {
        return Err("a project holds at most 500 layers".into());
    }
    let start = spec.start.unwrap_or(0.0);
    let end = spec.end.unwrap_or(p.duration.max(start + 1.0));
    check_times(start, end)?;
    let x = finite(spec.x.unwrap_or(p.width as f32 / 2.0), "x")?;
    let y = finite(spec.y.unwrap_or(p.height as f32 / 2.0), "y")?;
    let id = p.next_id;
    p.next_id += 1;
    let kind = match &spec.content {
        Content::Rect { .. } => "Rectangle",
        Content::Ellipse { .. } => "Ellipse",
        Content::Text { .. } => "Text",
        Content::Image { .. } => "Image",
        Content::Video { .. } => "Video",
        Content::Audio { .. } => "Audio",
    };
    p.layers.push(Layer {
        id,
        name: spec.name.unwrap_or_else(|| format!("{kind} {id}")),
        content: spec.content,
        start,
        end,
        visible: true,
        x: Track::fixed(x),
        y: Track::fixed(y),
        scale: Track::fixed(1.0),
        rotation: Track::fixed(0.0),
        opacity: Track::fixed(1.0),
        blend: Blend::Normal,
        effects: Vec::new(),
    });
    Ok(id)
}

/// Applies one command. Returns the id of the layer it created, if any.
/// On error the project is unchanged.
pub fn apply(p: &mut Project, command: Command) -> Result<Option<u64>, String> {
    match command {
        Command::SetCanvas { name, width, height, fps, duration, background } => {
            let w = width.unwrap_or(p.width);
            let h = height.unwrap_or(p.height);
            let f = fps.unwrap_or(p.fps);
            let d = duration.unwrap_or(p.duration);
            if !(16..=MAX_SIDE).contains(&w) || !(16..=MAX_SIDE).contains(&h) {
                return Err(format!("canvas sides must be 16 to {MAX_SIDE}"));
            }
            if !(1..=120).contains(&f) || !(d > 0.0 && d <= MAX_SECONDS) {
                return Err(format!("fps must be 1 to 120 and duration at most {MAX_SECONDS} s"));
            }
            if let Some(b) = &background {
                check_color(b)?;
            }
            (p.width, p.height, p.fps, p.duration) = (w, h, f, d);
            if let Some(n) = name {
                p.name = n;
            }
            if let Some(b) = background {
                p.background = b;
            }
        }
        Command::AddLayer { layer } => return add_layer(p, layer).map(Some),
        Command::UpdateLayer { id, name, content, start, end, visible, blend } => {
            let i = index_of(p, id)?;
            let l = &p.layers[i];
            let (s, e) = (start.unwrap_or(l.start), end.unwrap_or(l.end));
            check_times(s, e)?;
            if let Some(c) = &content {
                check_content(c)?;
            }
            let l = &mut p.layers[i];
            (l.start, l.end) = (s, e);
            if let Some(c) = content {
                l.content = c;
            }
            if let Some(n) = name {
                l.name = n;
            }
            if let Some(v) = visible {
                l.visible = v;
            }
            if let Some(b) = blend {
                l.blend = b;
            }
        }
        Command::Set { id, prop, value } => {
            finite(value, "value")?;
            let i = index_of(p, id)?;
            *p.layers[i].track_mut(prop) = Track::fixed(value);
        }
        Command::Keyframe { id, prop, t, value, ease } => {
            finite(t, "t")?;
            finite(value, "value")?;
            let i = index_of(p, id)?;
            p.layers[i].track_mut(prop).set_key(Key { t: t.max(0.0), v: value, ease });
        }
        Command::RemoveKeyframe { id, prop, t } => {
            let i = index_of(p, id)?;
            p.layers[i].track_mut(prop).keys.retain(|k| (k.t - t).abs() > 1e-3);
        }
        Command::SetEffects { id, effects } => {
            let i = index_of(p, id)?;
            for e in &effects {
                if let Effect::Tint { color, .. } | Effect::ChromaKey { color, .. } = e {
                    check_color(color)?;
                }
            }
            p.layers[i].effects = effects;
        }
        Command::RemoveLayer { id } => {
            let i = index_of(p, id)?;
            p.layers.remove(i);
        }
        Command::DuplicateLayer { id } => {
            let i = index_of(p, id)?;
            let mut copy = p.layers[i].clone();
            copy.id = p.next_id;
            p.next_id += 1;
            copy.name.push_str(" copy");
            let new_id = copy.id;
            p.layers.insert(i + 1, copy);
            return Ok(Some(new_id));
        }
        Command::ReorderLayer { id, index } => {
            let i = index_of(p, id)?;
            let layer = p.layers.remove(i);
            p.layers.insert(index.min(p.layers.len()), layer);
        }
        Command::Template { name, title } => templates::build(p, &name, &title)?,
    }
    Ok(None)
}
