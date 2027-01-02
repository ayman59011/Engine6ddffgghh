use crate::*;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, Serialize, Deserialize, JsonSchema)]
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
    /// 1 is the natural size.
    pub scale: Option<f32>,
    /// Row to share with other layers: another layer's `track`, or its id if that is 0.
    pub track: Option<u64>,
}

/// On or off settings of a layer. Leave out what should stay.
#[derive(Clone, Debug, Default, Serialize, Deserialize, JsonSchema)]
pub struct Flags {
    pub locked: Option<bool>,
    pub muted: Option<bool>,
    pub flip_x: Option<bool>,
    pub flip_y: Option<bool>,
    /// Video and audio only.
    pub reverse: Option<bool>,
    /// Stays in its place on the screen while the camera moves.
    pub pinned: Option<bool>,
}

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
pub struct Caption {
    pub start: f32,
    pub end: f32,
    pub text: String,
}

/// Where a layer goes in time.
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
pub struct Place {
    pub id: u64,
    pub start: f32,
    pub end: f32,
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
    /// Gives a property all its keyframes at once, in place of those it had.
    SetKeyframes {
        id: u64,
        prop: Prop,
        /// At least one, as t (seconds on the project timeline), v (the value) and ease.
        keys: Vec<Key>,
    },
    /// Marks that a layer goes along with something in the video layer `of`, or no longer. Its keyframes stay.
    Follow {
        id: u64,
        of: Option<u64>,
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
    /// A camera over the whole project. Near layers (z below 0) move more than far ones (z above 0) when it
    /// moves. What is left out of it is as usual. Leave `camera` out to remove it.
    SetCamera {
        camera: Option<Camera>,
    },
    /// Adds the camera if there is none.
    CameraKeyframe {
        prop: CameraProp,
        /// Seconds on the project timeline.
        t: f32,
        value: f32,
        #[serde(default)]
        ease: Ease,
    },
    /// Cuts a layer in two at `t` seconds. The new id is the part after the cut.
    Split {
        id: u64,
        t: f32,
    },
    /// Speed (0.25 to 4, video and audio only; the length changes with it and later clips on the row follow), crop and fades.
    SetClip {
        id: u64,
        speed: Option<f32>,
        crop: Option<Crop>,
        fade_in: Option<f32>,
        fade_out: Option<f32>,
    },
    /// Speed that changes inside a video or audio clip, for slow motion at the best moment.
    /// 2 to 8 points in seconds of the file, in order; none for an even speed. The length changes with it.
    SetPace {
        id: u64,
        points: Vec<Pace>,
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
    /// A mask of any shape, still or moving. Leave `outline` out to remove it.
    SetOutline {
        id: u64,
        outline: Option<Outline>,
    },
    /// Rubs parts out of a layer's picture with strokes, or brings them back. Replaces all its strokes.
    SetErased {
        id: u64,
        erased: Vec<Wipe>,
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
    /// Removes a layer and moves later ones on its row back to close the gap.
    RippleDelete {
        id: u64,
    },
    SetFlags {
        id: u64,
        flags: Flags,
    },
    /// For video and audio. Leave out what should stay.
    SetSound {
        id: u64,
        /// Takes out steady background noise, 0 to 1. About 0.5 suits most recordings.
        denoise: Option<f32>,
        /// Lowers this sound while the others are heard, 0 to 1. Set it on the music, not on the speech.
        duck: Option<f32>,
    },
    /// Equaliser, pitch, echo, room and voice of a video's or audio's sound. Replaces what was set before.
    SetTone {
        id: u64,
        tone: Tone,
    },
    MoveKeyframe {
        id: u64,
        prop: Prop,
        from: f32,
        to: f32,
    },
    SetTextStyle {
        id: u64,
        text_style: TextStyle,
    },
    /// Lets a text run along an arc, circle, wave or a line of your own, with its letters joined as they should be.
    /// Null makes it straight again. Keyframes of `along` move it.
    SetTextPath {
        id: u64,
        path: Option<TextPath>,
    },
    /// Makes a layer grow, fade, glow or turn with the music. Null stops it. A `wave` layer draws the sound itself.
    SetReact {
        id: u64,
        react: Option<React>,
    },
    /// Turns a rect, ellipse or shape into other shapes, each with its time, size and colour. Replaces all its
    /// earlier changes of shape; an empty list keeps it as it is.
    SetMorphs {
        id: u64,
        morphs: Vec<Morph>,
    },
    /// Leave `gradient` out to remove it.
    SetGradient {
        id: u64,
        gradient: Option<Gradient>,
    },
    /// A repeating movement. Leave `motion` out to remove it.
    SetMotion {
        id: u64,
        motion: Option<Motion>,
    },
    /// Holds the picture of a video still for `seconds` from `t`. Later layers on the row move on.
    Freeze {
        id: u64,
        t: f32,
        seconds: f32,
    },
    /// Moves a video's sound to an audio layer of its own.
    DetachAudio {
        id: u64,
    },
    /// Shows another file in place of a picture, video or sound: the same one after some work on it.
    /// `skipped` is how many seconds of the old file are missing at the start of the new one, 0 for a picture.
    /// `larger` is how many times as wide the new one is; the layer keeps its size on the canvas.
    Relink {
        id: u64,
        path: String,
        skipped: f32,
        #[serde(default = "same")]
        larger: f32,
    },
    /// Changes how a person is cut out, or puts the background back with null.
    /// The grey file itself is made by the cut_out_people tool.
    SetCutout {
        id: u64,
        cutout: Option<Cutout>,
    },
    /// Changes how much the skin is retouched, or puts it back as it was with null.
    /// The grey file itself is made by the retouch_skin tool.
    SetSkin {
        id: u64,
        skin: Option<Skin>,
    },
    /// Lets a layer go along with another one from now on: placed, turned, scaled and tilted with it, as a child
    /// in After Effects. It stays where it is at `t`, and its own keyframes still count. Without `parent` it is set
    /// free as it is at `t`. A `control` layer, which draws nothing, can be the parent of many. Slides,
    /// transitions and repeating motion of the parent are not passed on.
    SetParent {
        id: u64,
        parent: Option<u64>,
        t: f32,
        /// Becomes transparent with the parent too.
        #[serde(default)]
        fade: bool,
    },
    /// Ties two or more layers together, so that the window selects and moves them as one, or unties them.
    Group {
        ids: Vec<u64>,
        on: bool,
    },
    /// Gives layers new times at once. Each keeps the start of its file and is made shorter or longer at its end.
    Arrange {
        places: Vec<Place>,
    },
    /// Keeps only these parts of a layer, as [start, end] in project seconds, and closes the gaps.
    KeepRanges {
        id: u64,
        ranges: Vec<[f32; 2]>,
    },
    /// Subtitles, all on one row near the bottom.
    AddCaptions {
        captions: Vec<Caption>,
        /// Text size in pixels.
        size: Option<f32>,
        color: Option<String>,
    },
    /// Puts a layer on another layer's row, above it in the picture. Leave `with` out for a row of its own.
    JoinRow {
        id: u64,
        with: Option<u64>,
    },
    /// Lists files in the project's library without showing them.
    AddMedia {
        paths: Vec<String>,
    },
    /// Changes the canvas and moves and scales everything on it to fit.
    Resize {
        width: u32,
        height: u32,
    },
    /// Takes a file out of the library. Layers that use it stay.
    RemoveMedia {
        path: String,
    },
    /// Moves a whole row up (positive) or down in the stack.
    MoveRow {
        id: u64,
        by: i32,
    },
    /// Adds a copied layer.
    #[schemars(skip)]
    Paste {
        layer: Box<Layer>,
        start: f32,
    },
    /// Index 0 is the bottom.
    ReorderLayer {
        id: u64,
        index: usize,
    },
    /// Whether the project is made of still pages, such as slides or a poster, rather than of time.
    SetDesign {
        on: bool,
    },
    /// Adds an empty page after the open one, with its size, and opens it. The other commands then work on
    /// the new page. Returns its id.
    AddPage {
        name: Option<String>,
    },
    /// Copies a page with everything on it and opens the copy. Returns its id.
    /// Puts the brand's colours and fonts on every page. get_project tells the user's own brand.
    ApplyBrand {
        brand: Brand,
    },
    /// Pages of another project, as they are. Their files must already be where the pages say.
    #[schemars(skip)]
    InsertPages {
        pages: Vec<Page>,
    },
    DuplicatePage {
        id: u64,
    },
    /// Removes a page with everything on it.
    RemovePage {
        id: u64,
    },
    /// Index 0 is the first page.
    MovePage {
        id: u64,
        index: usize,
    },
    RenamePage {
        id: u64,
        name: String,
    },
    /// Opens another page in the window too. Commands on layers and the canvas work on the open page.
    OpenPage {
        id: u64,
    },
    /// Adds a ready design. See `TEMPLATES`.
    Template {
        name: String,
        title: String,
        /// Where to insert it, in seconds. Leave out to replace every layer of the open page.
        at: Option<f32>,
        /// What it says besides the title, in the order given in `TEMPLATES`. Usual words are used for
        /// what is left out, in Arabic if the title is.
        #[serde(default)]
        more: Vec<String>,
    },
}

fn same() -> f32 {
    1.0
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
        Content::Shape { width, height, color, .. } => {
            if !side(*width) || !side(*height) {
                return Err("shape size is out of range".into());
            }
            check_color(color)
        }
        Content::Particles(p) => {
            if !side(p.width) || !side(p.height) {
                return Err("shape size is out of range".into());
            }
            let fine = (0.0..=1.0).contains(&p.amount)
                && (0.0..=5.0).contains(&p.speed)
                && (0.1..=5.0).contains(&p.size)
                && (-2.0..=2.0).contains(&p.wind);
            if !fine {
                return Err("particles need an amount of 0 to 1, speed 0 to 5, size 0.1 to 5, wind -2 to 2".into());
            }
            check_color(&p.color)
        }
        Content::Chart(c) => {
            if !side(c.width) || !side(c.height) {
                return Err("shape size is out of range".into());
            }
            c.check()
        }
        Content::Table(c) => {
            if !side(c.width) {
                return Err("shape size is out of range".into());
            }
            c.check()
        }
        Content::Qr(c) => {
            if !side(c.size) {
                return Err("shape size is out of range".into());
            }
            c.check()
        }
        Content::Wave(w) => {
            if !side(w.width) || !side(w.height) {
                return Err("shape size is out of range".into());
            }
            w.check()
        }
        Content::Drawing { width, height, strokes } => {
            if !side(*width) || !side(*height) || strokes.iter().map(|s| s.points.len()).sum::<usize>() > 200_000 {
                return Err("the drawing is too large".into());
            }
            for s in strokes {
                check_color(&s.color)?;
                if !(0.5..=500.0).contains(&s.width) || !s.points.iter().flatten().all(|v| v.is_finite()) {
                    return Err("a stroke needs a width of 0.5 to 500 and points that are numbers".into());
                }
            }
            Ok(())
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
        Content::Control {} => Ok(()),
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
    p.layers.iter().position(|l| l.id == id).ok_or_else(|| match p.page_of(id) {
        Some(page) => format!("layer {id} is on page {page}: use open_page first"),
        None => format!("no layer with id {id}"),
    })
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
    let start = spec.start.unwrap_or(0.0);
    let end = spec.end.unwrap_or(p.duration.max(start + 1.0));
    check_times(start, end)?;
    let x = finite(spec.x.unwrap_or(p.width as f32 / 2.0), "x")?;
    let y = finite(spec.y.unwrap_or(p.height as f32 / 2.0), "y")?;
    let scale = finite(spec.scale.unwrap_or(1.0), "scale")?;
    let kind = match &spec.content {
        Content::Rect { .. } => "Rectangle",
        Content::Ellipse { .. } => "Ellipse",
        Content::Shape { .. } => "Shape",
        Content::Drawing { .. } => "Drawing",
        Content::Text { .. } => "Text",
        Content::Particles(_) => "Particles",
        Content::Wave(_) => "Wave",
        Content::Chart(_) => "Chart",
        Content::Table(_) => "Table",
        Content::Qr(_) => "Code",
        Content::Control {} => "Control",
        Content::Image { .. } => "Image",
        Content::Video { .. } => "Video",
        Content::Audio { .. } => "Audio",
    };
    let id = new_id(p)?;
    let layer = Layer {
        id,
        name: spec.name.unwrap_or_else(|| format!("{kind} {id}")),
        content: spec.content,
        start,
        end,
        track: spec.track.unwrap_or(0),
        x: Track::fixed(x),
        y: Track::fixed(y),
        scale: Track::fixed(scale),
        ..Layer::default()
    };
    if let Content::Image { path } | Content::Video { path, .. } | Content::Audio { path, .. } = &layer.content {
        let path = path.clone();
        add_media(p, path);
    }
    insert(p, layer);
    Ok(id)
}

fn add_media(p: &mut Project, path: String) {
    if !p.media.contains(&path) {
        p.media.push(path);
    }
}

fn new_id(p: &mut Project) -> Result<u64, String> {
    if p.layers.len() >= 500 {
        return Err("a project holds at most 500 layers".into());
    }
    p.next_id += 1;
    Ok(p.next_id - 1)
}

/// Puts a layer above the others on its row, so a row stays together in the stack.
fn insert(p: &mut Project, layer: Layer) {
    let i = p.layers.iter().rposition(|l| l.row() == layer.row()).map_or(p.layers.len(), |i| i + 1);
    p.layers.insert(i, layer);
}

fn check_key(k: Key) -> Result<Key, String> {
    finite(k.t, "t")?;
    finite(k.v, "value")?;
    if let Ease::Curve([x1, y1, x2, y2]) = k.ease {
        let fine =
            [x1, x2].iter().all(|v| (0.0..=1.0).contains(v)) && [y1, y2].iter().all(|v| (-1.0..=2.0).contains(v));
        if !fine {
            return Err("a curve's x is 0 to 1 and its y -1 to 2".into());
        }
    }
    Ok(Key { t: k.t.max(0.0), ..k })
}

impl Camera {
    fn checked(mut self) -> Result<Self, String> {
        for prop in CameraProp::ALL {
            let track = self.track_mut(prop);
            finite(track.value, "value")?;
            for key in std::mem::take(&mut track.keys) {
                track.set_key(check_key(key)?);
            }
            let fine = |v: f32| prop != CameraProp::Zoom || (0.1..=10.0).contains(&v);
            if !fine(track.value) || !track.keys.iter().all(|k| fine(k.v)) {
                return Err("the camera's zoom is 0.1 to 10".into());
            }
        }
        Ok(self)
    }
}

/// Moves a layer in time together with its animation.
fn shift(l: &mut Layer, by: f32) {
    l.start += by;
    l.end += by;
    for prop in Prop::ALL {
        l.track_mut(prop).keys.iter_mut().for_each(|k| k.t += by);
    }
    l.morphs.iter_mut().for_each(|m| m.t += by);
    if let Some(o) = &mut l.outline {
        o.keys.iter_mut().for_each(|k| k.t += by);
    }
}

/// Cuts layer `i` at `t` and returns the id of the later part, which stays on the same row.
fn split(p: &mut Project, i: usize, t: f32) -> Result<u64, String> {
    if !(t > p.layers[i].start + 0.01 && t < p.layers[i].end - 0.01) {
        return Err("the cut must be inside the layer".into());
    }
    let id = new_id(p)?;
    let first = &mut p.layers[i];
    first.track = first.row();
    let mut second = first.clone();
    second.id = id;
    let end = first.end;
    // Played backwards, the earlier part shows the later part of the file.
    let whole = first.clone();
    let part = if first.reverse { &mut first.content } else { &mut second.content };
    let skip = if second.reverse { end - t } else { t - second.start };
    if let Content::Video { offset, .. } | Content::Audio { offset, .. } = part {
        *offset = whole.reaches(*offset, skip);
    }
    (second.start, second.fade_in, second.transition_in) = (t, 0.0, None);
    (first.end, first.fade_out, first.transition_out) = (t, 0.0, None);
    p.layers.insert(i + 1, second);
    Ok(id)
}

/// Moves layers on `row` that start at or after `from`.
fn ripple(p: &mut Project, row: u64, from: f32, by: f32) {
    p.layers.iter_mut().filter(|l| l.row() == row && l.start >= from - 1e-3).for_each(|l| shift(l, by));
}

/// After layer `i` got longer or shorter: what followed it on its row still follows, and nothing is covered.
fn follow(p: &mut Project, i: usize, old_end: f32) {
    let (row, id, end) = (p.layers[i].row(), p.layers[i].id, p.layers[i].end);
    let later = |l: &Layer| l.row() == row && l.id != id && l.start >= old_end - 1e-3;
    let Some(next) = p.layers.iter().filter(|l| later(l)).map(|l| l.start).min_by(f32::total_cmp) else { return };
    if next - old_end < 0.02 || end > next {
        ripple(p, row, old_end, end - if next - old_end < 0.02 { old_end } else { next });
        // The layer itself does not move, however short it is.
        let l = &mut p.layers[i];
        if (l.end - end).abs() > 1e-6 {
            shift(l, end - l.end);
        }
    }
}

/// A layer that is left alone in its group has none.
fn end_lone_groups(p: &mut Project) {
    let groups: Vec<u64> = p.layers.iter().map(|l| l.group).collect();
    let alone = |g: u64| groups.iter().filter(|o| **o == g).count() < 2;
    p.layers.iter_mut().filter(|l| alone(l.group)).for_each(|l| l.group = 0);
}

/// Applies one command. Returns the id of the layer or page it created, if any.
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
            let moved = content.is_none() && start.is_some() && ((e - s) - (l.end - l.start)).abs() < 1e-3;
            let mut e = e;
            if let (true, None, Content::Video { offset, .. } | Content::Audio { offset, .. }) =
                (content.is_none() && !moved, l.freeze, &l.content)
            {
                // An edge cannot be dragged to before the file begins.
                if l.reverse {
                    e = e.min(l.end + l.lasts(0.0, *offset));
                } else {
                    s = s.max(l.start - l.lasts(0.0, *offset));
                }
            }
            check_times(s, e)?;
            if let Some(c) = &content {
                check_content(c)?;
            }
            let l = &mut p.layers[i];
            if moved {
                shift(l, s - l.start);
            } else if content.is_none() {
                let delta = if l.reverse { l.end - e } else { s - l.start };
                let whole = l.clone();
                if let Content::Video { offset, .. } | Content::Audio { offset, .. } = &mut l.content {
                    *offset = whole.reaches(*offset, delta).max(0.0);
                }
            }
            (l.start, l.end) = (s, e);
            if let Some(c) = content {
                let file = |c: &Content| match c {
                    Content::Image { path } | Content::Video { path, .. } => Some(path.clone()),
                    _ => None,
                };
                if file(&c) != file(&l.content) {
                    (l.cutout, l.skin) = (None, None);
                }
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
            let key = check_key(Key { t, v: value, ease })?;
            let i = index_of(p, id)?;
            p.layers[i].track_mut(prop).set_key(key);
        }
        Command::SetKeyframes { id, prop, keys } => {
            let i = index_of(p, id)?;
            let (Some(first), 1..=20_000) = (keys.first(), keys.len()) else {
                return Err("give 1 to 20000 keyframes".into());
            };
            let mut track = Track::fixed(first.v);
            for key in keys {
                track.set_key(check_key(key)?);
            }
            *p.layers[i].track_mut(prop) = track;
        }
        Command::Follow { id, of } => {
            let i = index_of(p, id)?;
            of.map_or(Ok(0), |v| index_of(p, v))?;
            p.layers[i].follows = of.unwrap_or(0);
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
                if let Effect::Curves { all, red, green, blue } = e {
                    [all, red, green, blue].into_iter().try_for_each(|c| curve::check(c))?;
                }
            }
            p.layers[i].effects = effects;
        }
        Command::SetCamera { camera } => {
            p.camera = camera.map(|c| c.checked()).transpose()?;
        }
        Command::CameraKeyframe { prop, t, value, ease } => {
            let mut camera = p.camera.clone().unwrap_or_default();
            camera.track_mut(prop).set_key(check_key(Key { t, v: value, ease })?);
            p.camera = Some(camera.checked()?);
        }
        Command::Split { id, t } => {
            let i = index_of(p, id)?;
            return split(p, i, t).map(Some);
        }
        Command::SetClip { id, speed, crop, fade_in, fade_out } => {
            let i = index_of(p, id)?;
            let l = &p.layers[i];
            if let Some(s) = speed {
                if !(0.25..=4.0).contains(&s) {
                    return Err("speed must be 0.25 to 4".into());
                }
                if s != 1.0 && !l.is_media() {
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
            let old_end = l.end;
            if let Some(s) = speed {
                l.end = l.start + (l.end - l.start) * l.speed / s;
                l.speed = s;
            }
            l.crop = crop.unwrap_or(l.crop);
            l.fade_in = fade_in.unwrap_or(l.fade_in);
            l.fade_out = fade_out.unwrap_or(l.fade_out);
            if p.layers[i].end != old_end {
                follow(p, i, old_end);
            }
        }
        Command::SetPace { id, points } => {
            let i = index_of(p, id)?;
            pace::check(&points)?;
            let l = &mut p.layers[i];
            let (Content::Video { offset, .. } | Content::Audio { offset, .. }) = l.content else {
                return Err("only video and audio have a speed".into());
            };
            let old_end = l.end;
            let until = l.reaches(offset, l.end - l.start);
            l.pace = points;
            if l.freeze.is_none() {
                l.end = l.start + l.lasts(offset, until);
                follow(p, i, old_end);
            }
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
                let all = [m.x, m.y, m.width, m.height, m.feather, m.radius];
                if !all.iter().all(|v| v.is_finite()) || all[2..].iter().any(|v| *v < 0.0) {
                    return Err("mask values must be numbers, and sizes not negative".into());
                }
            }
            p.layers[i].mask = mask;
        }
        Command::SetOutline { id, outline } => {
            let i = index_of(p, id)?;
            outline.as_ref().map_or(Ok(()), Outline::check)?;
            p.layers[i].outline = outline;
        }
        Command::SetErased { id, erased } => {
            let i = index_of(p, id)?;
            let fine = |w: &Wipe| {
                (1..=4000).contains(&w.points.len())
                    && w.points.iter().flatten().all(|v| (-20.0..=20.0).contains(v))
                    && w.width > 0.0
                    && w.width <= 4.0
                    && (0.0..=1.0).contains(&w.soft)
            };
            if erased.len() > 1000 || !erased.iter().all(fine) {
                return Err("an eraser stroke needs points, a width up to 4 and a softness from 0 to 1".into());
            }
            p.layers[i].erased = erased;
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
            links::release(p, id);
            p.layers.remove(i);
            end_lone_groups(p);
        }
        Command::RippleDelete { id } => {
            let i = index_of(p, id)?;
            links::release(p, id);
            let gone = p.layers.remove(i);
            // A layer that owned its row leaves the row to the others.
            ripple(p, gone.row(), gone.end, gone.start - gone.end);
            end_lone_groups(p);
        }
        Command::SetFlags { id, flags } => {
            let i = index_of(p, id)?;
            let l = &mut p.layers[i];
            if flags.reverse == Some(true) && !l.is_media() {
                return Err("only video and audio can play backwards".into());
            }
            l.locked = flags.locked.unwrap_or(l.locked);
            l.muted = flags.muted.unwrap_or(l.muted);
            l.flip_x = flags.flip_x.unwrap_or(l.flip_x);
            l.flip_y = flags.flip_y.unwrap_or(l.flip_y);
            l.reverse = flags.reverse.unwrap_or(l.reverse);
            l.pinned = flags.pinned.unwrap_or(l.pinned);
        }
        Command::SetSound { id, denoise, duck } => {
            let i = index_of(p, id)?;
            if !p.layers[i].is_media() {
                return Err("only video and audio have sound".into());
            }
            if ![denoise, duck].iter().flatten().all(|v| (0.0..=1.0).contains(v)) {
                return Err("denoise and duck are 0 to 1".into());
            }
            p.layers[i].denoise = denoise.unwrap_or(p.layers[i].denoise);
            p.layers[i].duck = duck.unwrap_or(p.layers[i].duck);
        }
        Command::SetTone { id, tone } => {
            let i = index_of(p, id)?;
            if !p.layers[i].is_media() {
                return Err("only video and audio have sound".into());
            }
            tone.check()?;
            p.layers[i].tone = tone;
        }
        Command::MoveKeyframe { id, prop, from, to } => {
            finite(to, "to")?;
            let i = index_of(p, id)?;
            let track = p.layers[i].track_mut(prop);
            let k = track.keys.iter().position(|k| (k.t - from).abs() <= 1e-3).ok_or("no keyframe at that time")?;
            let key = track.keys.remove(k);
            track.set_key(Key { t: to.max(0.0), ..key });
        }
        Command::SetTextStyle { id, text_style } => {
            let i = index_of(p, id)?;
            if !text_style.background.is_empty() {
                check_color(&text_style.background)?;
            }
            if !(0.8..=4.0).contains(&text_style.line_height) || !(0.05..=60.0).contains(&text_style.reveal_seconds) {
                return Err("line height is 0.8 to 4 and a reveal lasts 0.05 to 60 seconds".into());
            }
            p.layers[i].text_style = text_style;
        }
        Command::SetTextPath { id, path } => {
            let i = index_of(p, id)?;
            if !matches!(p.layers[i].content, Content::Text { .. }) {
                return Err("only a text can run along a line".into());
            }
            path.as_ref().map_or(Ok(()), TextPath::check)?;
            p.layers[i].text_path = path;
        }
        Command::SetReact { id, react } => {
            let i = index_of(p, id)?;
            if matches!(p.layers[i].content, Content::Audio { .. }) {
                return Err("a sound cannot be seen".into());
            }
            react.as_ref().map_or(Ok(()), React::check)?;
            p.layers[i].react = react;
        }
        Command::SetMorphs { id, mut morphs } => {
            let i = index_of(p, id)?;
            if p.layers[i].content.figure().is_none() {
                return Err("only a rect, ellipse or shape can turn into another shape".into());
            }
            if morphs.len() > morph::MOST {
                return Err(format!("a shape changes at most {} times", morph::MOST));
            }
            morphs.iter().try_for_each(Morph::check)?;
            morphs.sort_by(|a, b| a.t.total_cmp(&b.t));
            p.layers[i].morphs = morphs;
        }
        Command::SetGradient { id, gradient } => {
            let i = index_of(p, id)?;
            if let Some(g) = &gradient {
                check_color(&g.from)?;
                check_color(&g.to)?;
                finite(g.angle, "angle")?;
            }
            p.layers[i].gradient = gradient;
        }
        Command::SetMotion { id, motion } => {
            let i = index_of(p, id)?;
            if let Some(m) = motion {
                if !(0.0..=1.0).contains(&m.amount) || !(0.05..=10.0).contains(&m.speed) {
                    return Err("motion amount is 0 to 1 and speed 0.05 to 10".into());
                }
            }
            p.layers[i].motion = motion;
        }
        Command::Freeze { id, t, seconds } => {
            let i = index_of(p, id)?;
            if !matches!(p.layers[i].content, Content::Video { .. }) {
                return Err("only a video can be frozen".into());
            }
            if !(0.05..=MAX_SECONDS).contains(&seconds) {
                return Err("give a number of seconds to hold".into());
            }
            let source = p.layers[i].source_time(t);
            let mut next = p.clone();
            let later = split(&mut next, i, t)?;
            let id = new_id(&mut next)?;
            let mut still = next.layers[i].clone();
            ripple(&mut next, still.row(), t, seconds);
            (still.id, still.freeze, still.start, still.end) = (id, source, t, t + seconds);
            (still.fade_in, still.transition_in) = (0.0, None);
            let at = index_of(&next, later)?;
            next.layers.insert(at, still);
            *p = next;
            return Ok(Some(id));
        }
        Command::DetachAudio { id } => {
            let i = index_of(p, id)?;
            let Content::Video { path, offset, volume } = p.layers[i].content.clone() else {
                return Err("only a video has sound to take out".into());
            };
            let new = new_id(p)?;
            let mut sound = p.layers[i].clone();
            (sound.id, sound.track, sound.name) = (new, 0, format!("Audio {new}"));
            sound.content = Content::Audio { path, offset, volume };
            (sound.transition_in, sound.transition_out, sound.motion) = (None, None, None);
            sound.effects.clear();
            (sound.react, sound.parent) = (None, None);
            (sound.cutout, sound.skin, sound.outline, sound.erased) = (None, None, None, Vec::new());
            p.layers[i].muted = true;
            // Below everything, as sound rows usually are.
            p.layers.insert(0, sound);
            return Ok(Some(new));
        }
        Command::Relink { id, path, skipped, larger } => {
            finite(skipped, "skipped")?;
            if !(0.1..=10.0).contains(&larger) {
                return Err("larger must be 0.1 to 10".into());
            }
            let i = index_of(p, id)?;
            let l = &mut p.layers[i];
            if path.is_empty() {
                return Err("name a file".into());
            }
            match &mut l.content {
                Content::Video { path: old, offset, .. } | Content::Audio { path: old, offset, .. } => {
                    old.clone_from(&path);
                    *offset = (*offset - skipped).max(0.0);
                }
                Content::Image { path: old } => {
                    old.clone_from(&path);
                    l.rescale(larger);
                    links::rest_changes(p, id, |rest| rest.scale(1.0 / larger as f64));
                    add_media(p, path);
                    return Ok(None);
                }
                _ => return Err("only pictures, video and audio have another version".into()),
            }
            l.pace.iter_mut().for_each(|p| p.at -= skipped);
            l.freeze = l.freeze.map(|f| (f - skipped).max(0.0));
            l.rescale(larger);
            match &mut l.cutout {
                // The same moments and places, only finer.
                Some(c) if larger != 1.0 => (c.from, c.to) = (c.from - skipped, c.to - skipped),
                // It belongs to the old file.
                c => *c = None,
            }
            match &mut l.skin {
                Some(s) if larger != 1.0 => (s.from, s.to) = (s.from - skipped, s.to - skipped),
                s => *s = None,
            }
            links::rest_changes(p, id, |rest| rest.scale(1.0 / larger as f64));
            add_media(p, path);
        }
        Command::SetSkin { id, skin } => {
            let i = index_of(p, id)?;
            if let Some(s) = &skin {
                if !matches!(p.layers[i].content, Content::Video { .. } | Content::Image { .. }) {
                    return Err("skin is retouched in pictures and videos only".into());
                }
                let part = 0.0..=1.0;
                if s.path.is_empty()
                    || !part.contains(&s.smooth)
                    || !part.contains(&s.even)
                    || !(-1.0..=1.0).contains(&s.light)
                {
                    return Err("retouched skin needs its file, smooth and even of 0 to 1 and light of -1 to 1".into());
                }
                finite(s.from, "from")?;
                finite(s.to, "to")?;
            }
            p.layers[i].skin = skin;
        }
        Command::SetCutout { id, cutout } => {
            let i = index_of(p, id)?;
            if let Some(c) = &cutout {
                if !matches!(p.layers[i].content, Content::Video { .. } | Content::Image { .. }) {
                    return Err("people are cut out of pictures and videos only".into());
                }
                if c.path.is_empty() || !(0.0..=100.0).contains(&c.blur) || !(-1.0..=1.0).contains(&c.edge) {
                    return Err("a cut-out needs its file, a blur of 0 to 100 and an edge of -1 to 1".into());
                }
                finite(c.from, "from")?;
                finite(c.to, "to")?;
            }
            p.layers[i].cutout = cutout;
        }
        Command::SetParent { id, parent, t, fade } => {
            finite(t, "t")?;
            let i = index_of(p, id)?;
            links::set(p, i, parent, t, fade)?;
        }
        Command::Group { ids, on } => {
            for id in &ids {
                index_of(p, *id)?;
            }
            if on && !ids.iter().any(|id| *id != ids[0]) {
                return Err("a group needs two layers or more".into());
            }
            let group = if on { p.next_id } else { 0 };
            p.next_id += u64::from(on);
            p.layers.iter_mut().filter(|l| ids.contains(&l.id)).for_each(|l| l.group = group);
            end_lone_groups(p);
        }
        Command::Arrange { places } => {
            let mut next = p.clone();
            for Place { id, start, end } in places {
                let plain = |start, end| Command::UpdateLayer {
                    id,
                    name: None,
                    content: None,
                    start,
                    end,
                    visible: None,
                    blend: None,
                };
                check_times(start, end)?;
                let from = next.layers[index_of(&next, id)?].start;
                apply(&mut next, plain(None, Some(from + end - start)))?;
                let long = next.layers[index_of(&next, id)?].end - from;
                apply(&mut next, plain(Some(start), Some(start + long)))?;
            }
            *p = next;
        }
        Command::KeepRanges { id, mut ranges } => {
            let layer = p.layers[index_of(p, id)?].clone();
            ranges.sort_by(|a, b| a[0].total_cmp(&b[0]));
            let mut kept: Vec<[f32; 2]> = Vec::new();
            for [a, b] in ranges {
                let (a, b) = (a.max(layer.start), b.min(layer.end));
                match kept.last_mut() {
                    Some(last) if a <= last[1] => last[1] = last[1].max(b),
                    _ if b - a > 0.05 => kept.push([a, b]),
                    _ => {}
                }
            }
            if kept.is_empty() {
                return Err("nothing would be left of the layer".into());
            }
            let mut next = p.clone();
            // Cut from the end so that earlier times stay valid, then drop the unwanted parts.
            let mut cuts: Vec<f32> = kept.iter().flatten().copied().collect();
            cuts.reverse();
            for t in cuts {
                let _ = split(&mut next, index_of(p, id)?, t);
            }
            let row = next.layers[index_of(&next, id)?].row();
            let inside = |l: &Layer| {
                let middle = (l.start + l.end) / 2.0;
                l.row() != row
                    || middle < layer.start
                    || middle > layer.end
                    || kept.iter().any(|[a, b]| (*a..*b).contains(&middle))
            };
            let mut gone: Vec<(f32, f32)> =
                next.layers.iter().filter(|l| !inside(l)).map(|l| (l.start, l.end)).collect();
            next.layers.retain(inside);
            gone.sort_by(|a, b| b.0.total_cmp(&a.0));
            for (start, end) in gone {
                ripple(&mut next, row, end, start - end);
            }
            *p = next;
        }
        Command::AddCaptions { captions, size, color } => {
            if captions.is_empty() || captions.len() > 400 {
                return Err("give 1 to 400 captions".into());
            }
            let mut next = p.clone();
            let (w, h) = (next.width as f32, next.height as f32);
            let size = size.unwrap_or(w.min(h) * 0.06);
            let color = color.unwrap_or_else(|| "#ffffff".into());
            let mut row = None;
            for c in captions {
                let content = Content::Text { text: c.text, size, color: color.clone(), font: String::new() };
                let (start, end) = (Some(c.start), Some(c.end));
                let y = Some(h * 0.86);
                let spec = LayerSpec { content, start, end, y, track: row, ..LayerSpec::default() };
                let id = add_layer(&mut next, spec)?;
                let i = index_of(&next, id)?;
                let l = &mut next.layers[i];
                l.track = *row.get_or_insert(id);
                l.style.outline = (size * 0.07).max(1.0);
                l.text_style.bold = true;
            }
            *p = next;
            return Ok(row);
        }
        Command::JoinRow { id, with } => {
            let i = index_of(p, id)?;
            let row = match with {
                Some(other) => {
                    let j = index_of(p, other)?;
                    let row = p.layers[j].row();
                    // Fix the row's name before its owner could leave.
                    p.layers.iter_mut().filter(|l| l.row() == row).for_each(|l| l.track = row);
                    row
                }
                None => {
                    let row = p.layers[i].row();
                    p.layers.iter_mut().filter(|l| l.row() == row).for_each(|l| l.track = row);
                    // The id may already name a row that others stay on.
                    if p.layers.iter().any(|l| l.id != id && l.row() == id) {
                        new_id(p)?
                    } else {
                        id
                    }
                }
            };
            let mut layer = p.layers.remove(i);
            layer.track = row;
            if with.is_some() {
                insert(p, layer);
            } else {
                p.layers.insert(i.min(p.layers.len()), layer);
            }
        }
        Command::AddMedia { paths } => {
            if p.media.len() + paths.len() > 2000 {
                return Err("the library holds at most 2000 files".into());
            }
            for path in &paths {
                check_path(path)?;
            }
            paths.into_iter().for_each(|path| add_media(p, path));
        }
        Command::Resize { width, height } => {
            let (old_w, old_h) = (p.width as f32, p.height as f32);
            let size = Command::SetCanvas {
                name: None,
                width: Some(width),
                height: Some(height),
                fps: None,
                duration: None,
                background: None,
            };
            apply(p, size)?;
            let (w, h) = (width as f32, height as f32);
            let k = (w / old_w).min(h / old_h);
            let each = |track: &mut Track, f: &dyn Fn(f32) -> f32| {
                track.value = f(track.value);
                track.keys.iter_mut().for_each(|key| key.v = f(key.v));
            };
            // Each layer stays as many times further than the camera's usual distance.
            let deep = space::distance(width, height) / space::distance(old_w as u32, old_h as u32);
            if let Some(c) = &mut p.camera {
                each(&mut c.x, &|v| v * k);
                each(&mut c.y, &|v| v * k);
            }
            for l in &mut p.layers {
                each(&mut l.x, &|v| w / 2.0 + (v - old_w / 2.0) * k);
                each(&mut l.y, &|v| h / 2.0 + (v - old_h / 2.0) * k);
                each(&mut l.scale, &|v| v * k);
                each(&mut l.z, &|v| v * deep);
                if let Some(link) = &mut l.parent {
                    link.moves([old_w, old_h], [w, h], k, deep);
                }
            }
        }
        Command::RemoveMedia { path } => p.media.retain(|m| *m != path),
        Command::MoveRow { id, by } => {
            let row = p.layers[index_of(p, id)?].row();
            let mut rows: Vec<u64> = Vec::new();
            for l in &p.layers {
                if !rows.contains(&l.row()) {
                    rows.push(l.row());
                }
            }
            let from = rows.iter().position(|r| *r == row).unwrap_or(0);
            let to = (from as i64 + by as i64).clamp(0, rows.len() as i64 - 1) as usize;
            let moved = rows.remove(from);
            rows.insert(to, moved);
            p.layers.sort_by_key(|l| rows.iter().position(|r| *r == l.row()));
        }
        Command::Paste { layer, start } => {
            check_times(start, start + layer.end - layer.start)?;
            check_content(&layer.content)?;
            let id = new_id(p)?;
            let mut copy = *layer;
            let by = start - copy.start;
            shift(&mut copy, by);
            (copy.id, copy.track, copy.group) = (id, 0, 0);
            // The number of its parent may mean another layer here.
            copy.parent = None;
            p.layers.push(copy);
            return Ok(Some(id));
        }
        Command::DuplicateLayer { id } => {
            let i = index_of(p, id)?;
            let new = new_id(p)?;
            let mut copy = p.layers[i].clone();
            (copy.id, copy.track, copy.group) = (new, 0, 0);
            copy.name.push_str(" copy");
            // Above the whole row, so the row stays together.
            let row = p.layers[i].row();
            let at = p.layers.iter().rposition(|l| l.row() == row).unwrap_or(i) + 1;
            p.layers.insert(at, copy);
            return Ok(Some(new));
        }
        Command::ReorderLayer { id, index } => {
            let i = index_of(p, id)?;
            let layer = p.layers.remove(i);
            p.layers.insert(index.min(p.layers.len()), layer);
        }
        Command::ApplyBrand { brand } => brand::put(p, &brand)?,
        Command::SetDesign { on } => p.design = on,
        Command::AddPage { name } => return pages::add(p, name).map(Some),
        Command::InsertPages { pages } => return pages::insert(p, pages).map(Some),
        Command::DuplicatePage { id } => return pages::duplicate(p, id).map(Some),
        Command::RemovePage { id } => pages::remove(p, id)?,
        Command::MovePage { id, index } => pages::rearrange(p, id, index)?,
        Command::RenamePage { id, name } => pages::rename(p, id, name)?,
        Command::OpenPage { id } => pages::open(p, id)?,
        Command::Template { name, title, at, more } => templates::build(p, &name, &title, at, &more)?,
    }
    Ok(None)
}

/// Reads an .srt or .vtt subtitle file.
pub fn parse_srt(text: &str) -> Vec<Caption> {
    fn time(s: &str) -> Option<f32> {
        let s = s.split_whitespace().next()?.replace(',', ".");
        s.split(':').try_fold(0.0, |total, part| Some(total * 60.0 + part.parse::<f32>().ok()?))
    }
    let text = text.trim_start_matches('\u{feff}').replace("\r\n", "\n");
    let mut out = Vec::new();
    for block in text.split("\n\n") {
        let mut lines = block.lines().skip_while(|l| !l.contains("-->"));
        let Some((a, b)) = lines.next().and_then(|l| l.split_once("-->")) else { continue };
        let words = lines.collect::<Vec<_>>().join("\n").trim().to_string();
        if let (Some(start), Some(end), false) = (time(a), time(b), words.is_empty()) {
            if end > start {
                out.push(Caption { start, end, text: words });
            }
        }
    }
    out
}
