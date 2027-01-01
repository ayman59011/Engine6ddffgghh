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
    /// Cuts a layer in two at `t` seconds. The new id is the part after the cut.
    Split {
        id: u64,
        t: f32,
    },
    /// Speed (0.25 to 4, video and audio only; the length changes with it), crop and fades.
    SetClip {
        id: u64,
        speed: Option<f32>,
        crop: Option<Crop>,
        fade_in: Option<f32>,
        fade_out: Option<f32>,
    },
    /// Outline and shadow.
    SetStyle {
        id: u64,
        style: Style,
    },
    /// Leave `mask` out to remove it.
    SetMask {
        id: u64,
        mask: Option<Mask>,
    },
    /// Sets both ends; leave one out for no transition there.
    SetTransitions {
        id: u64,
        enter: Option<Transition>,
        exit: Option<Transition>,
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
        Content::Text { text, size, color, font } => {
            if font.len() > 100 {
                return Err("font name is too long".into());
            }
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
        speed: 1.0,
        crop: Crop::default(),
        fade_in: 0.0,
        fade_out: 0.0,
        style: Style::default(),
        mask: None,
        transition_in: None,
        transition_out: None,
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
            let (mut s, e) = (start.unwrap_or(l.start), end.unwrap_or(l.end));
            // Without new content this is a move or trim on the timeline.
            let moved = content.is_none() && s != l.start && ((e - s) - (l.end - l.start)).abs() < 1e-3;
            let trimmed = content.is_none() && s != l.start && !moved;
            if let (true, Content::Video { offset, .. } | Content::Audio { offset, .. }) = (trimmed, &l.content) {
                // The left edge cannot be dragged to before the file begins.
                s = s.max(l.start - offset / l.speed);
            }
            check_times(s, e)?;
            if let Some(c) = &content {
                check_content(c)?;
            }
            let l = &mut p.layers[i];
            let delta = s - l.start;
            if moved {
                for prop in Prop::ALL {
                    l.track_mut(prop).keys.iter_mut().for_each(|k| k.t += delta);
                }
            }
            if trimmed {
                let speed = l.speed;
                if let Content::Video { offset, .. } | Content::Audio { offset, .. } = &mut l.content {
                    *offset = (*offset + delta * speed).max(0.0);
                }
            }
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
        Command::Split { id, t } => {
            let i = index_of(p, id)?;
            let l = &p.layers[i];
            if !(t > l.start + 0.01 && t < l.end - 0.01) {
                return Err("the cut must be inside the layer".into());
            }
            if p.layers.len() >= 500 {
                return Err("a project holds at most 500 layers".into());
            }
            let mut second = l.clone();
            second.id = p.next_id;
            p.next_id += 1;
            let speed = second.speed;
            if let Content::Video { offset, .. } | Content::Audio { offset, .. } = &mut second.content {
                *offset += (t - second.start) * speed;
            }
            (second.start, second.fade_in, second.transition_in) = (t, 0.0, None);
            let new_id = second.id;
            let first = &mut p.layers[i];
            (first.end, first.fade_out, first.transition_out) = (t, 0.0, None);
            p.layers.insert(i + 1, second);
            return Ok(Some(new_id));
        }
        Command::SetClip { id, speed, crop, fade_in, fade_out } => {
            let i = index_of(p, id)?;
            let l = &p.layers[i];
            if let Some(s) = speed {
                if !(0.25..=4.0).contains(&s) {
                    return Err("speed must be 0.25 to 4".into());
                }
                if s != 1.0 && !matches!(l.content, Content::Video { .. } | Content::Audio { .. }) {
                    return Err("only video and audio have a speed".into());
                }
            }
            if let Some(c) = crop {
                let sides = [c.left, c.top, c.right, c.bottom];
                if !sides.iter().all(|v| (0.0..1.0).contains(v)) || c.left + c.right > 0.95 || c.top + c.bottom > 0.95 {
                    return Err("crop fractions must be 0 or more and leave some of the picture".into());
                }
            }
            for f in [fade_in, fade_out].into_iter().flatten() {
                if !(0.0..=MAX_SECONDS).contains(&f) {
                    return Err("a fade is a number of seconds, 0 or more".into());
                }
            }
            let l = &mut p.layers[i];
            if let Some(s) = speed {
                l.end = l.start + (l.end - l.start) * l.speed / s;
                l.speed = s;
            }
            l.crop = crop.unwrap_or(l.crop);
            l.fade_in = fade_in.unwrap_or(l.fade_in);
            l.fade_out = fade_out.unwrap_or(l.fade_out);
        }
        Command::SetStyle { id, style } => {
            let i = index_of(p, id)?;
            check_color(&style.outline_color)?;
            check_color(&style.shadow_color)?;
            let s = &style;
            if !(0.0..=100.0).contains(&s.outline)
                || !(0.0..=100.0).contains(&s.shadow_blur)
                || ![s.shadow_x, s.shadow_y].iter().all(|v| (-500.0..=500.0).contains(v))
            {
                return Err("outline and blur are 0 to 100, shadow offsets -500 to 500".into());
            }
            p.layers[i].style = style;
        }
        Command::SetMask { id, mask } => {
            let i = index_of(p, id)?;
            if let Some(m) = mask {
                let all = [m.x, m.y, m.width, m.height, m.feather];
                if !all.iter().all(|v| v.is_finite()) || m.width < 0.0 || m.height < 0.0 || m.feather < 0.0 {
                    return Err("mask values must be numbers, sizes and feather not negative".into());
                }
            }
            p.layers[i].mask = mask;
        }
        Command::SetTransitions { id, enter, exit } => {
            let i = index_of(p, id)?;
            if ![enter, exit].iter().flatten().all(|t| (0.05..=30.0).contains(&t.seconds)) {
                return Err("a transition lasts 0.05 to 30 seconds".into());
            }
            (p.layers[i].transition_in, p.layers[i].transition_out) = (enter, exit);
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
