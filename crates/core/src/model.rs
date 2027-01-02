use crate::curve::Curve;
use crate::figures::{Chart, Qr, Table};
use crate::links::Link;
use crate::outline::Outline;
use crate::pace::{self, Pace};
use crate::pages::Page;
use crate::space::Camera;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Longest canvas side and longest project, to keep renders within memory and time.
pub const MAX_SIDE: u32 = 4096;
pub const MAX_SECONDS: f32 = 600.0;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Project {
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    /// Seconds.
    pub duration: f32,
    /// `#rrggbb` or `#rrggbbaa`.
    pub background: String,
    /// Bottom layer first.
    pub layers: Vec<Layer>,
    /// Files in the library, used or not.
    #[serde(default)]
    pub media: Vec<String>,
    /// Without one, layers are seen straight from the front.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub camera: Option<Camera>,
    /// Made of still pages rather than of time, such as slides or a poster.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub design: bool,
    /// The id of the open page. The canvas, its layers and camera above are those of this page.
    #[serde(default)]
    pub page: u64,
    /// Empty when the user gave it none.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub page_name: String,
    /// The other pages, in their order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pages: Vec<Page>,
    /// How many of them come before the open one.
    #[serde(default)]
    pub pages_before: usize,
    /// Also numbers the pages, so that no two things in a project share a number.
    pub next_id: u64,
}

impl Default for Project {
    fn default() -> Self {
        Self {
            name: "Untitled".into(),
            width: 1280,
            height: 720,
            fps: 30,
            duration: 5.0,
            background: "#101018".into(),
            layers: Vec::new(),
            media: Vec::new(),
            camera: None,
            design: false,
            page: 0,
            page_name: String::new(),
            pages: Vec::new(),
            pages_before: 0,
            next_id: 1,
        }
    }
}

impl Project {
    /// End of the last layer.
    pub fn content_end(&self) -> f32 {
        self.layers.iter().map(|l| l.end).fold(0.0, f32::max)
    }
    pub fn layer(&self, id: u64) -> Option<&Layer> {
        self.layers.iter().find(|l| l.id == id)
    }
    /// Every path that the project keeps, also those of files that are only in its library.
    pub fn paths_mut(&mut self) -> Vec<&mut String> {
        let mut all: Vec<&mut String> = self.media.iter_mut().collect();
        for l in self.layers.iter_mut().chain(self.pages.iter_mut().flat_map(|p| &mut p.layers)) {
            if let Content::Image { path } | Content::Video { path, .. } | Content::Audio { path, .. } = &mut l.content
            {
                all.push(path);
            }
            all.extend(l.cutout.as_mut().map(|c| &mut c.path));
            all.extend(l.skin.as_mut().map(|s| &mut s.path));
            all.extend(l.effects.iter_mut().filter_map(|e| match e {
                Effect::Lut { path, .. } => Some(path),
                _ => None,
            }));
        }
        all
    }
    /// The same project with the full path of every file, to be used away from its folder `base`.
    pub fn with_whole_paths(&self, base: &std::path::Path) -> Self {
        let mut copy = self.clone();
        for path in copy.paths_mut() {
            *path = base.join(&*path).to_string_lossy().into_owned();
        }
        copy
    }
    pub fn frame_count(&self) -> u32 {
        (self.duration * self.fps as f32).round().max(1.0) as u32
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Layer {
    pub id: u64,
    pub name: String,
    pub content: Content,
    pub start: f32,
    pub end: f32,
    pub visible: bool,
    /// Layers with the same track share a row on the timeline. 0 means a row of its own.
    pub track: u64,
    /// Layers with the same number, other than 0, are selected and moved together.
    pub group: u64,
    /// The video layer with something in it that this layer goes along with, or 0. Its place and size then
    /// change as one path.
    pub follows: u64,
    /// The layer that this one goes along with: placed, turned, scaled and tilted with it.
    pub parent: Option<Link>,
    /// Protected from changes in the window.
    pub locked: bool,
    pub muted: bool,
    /// Centre of the layer on the canvas, in pixels.
    pub x: Track,
    pub y: Track,
    pub scale: Track,
    /// Degrees, clockwise.
    pub rotation: Track,
    /// 0 to 1.
    pub opacity: Track,
    /// Multiplies the loudness of video and audio.
    pub volume: Track,
    /// How much further from the camera than the canvas, in pixels; below 0 is nearer. The order of
    /// drawing stays that of the rows.
    pub z: Track,
    /// Degrees. Above 0 the top leans away.
    pub tilt_x: Track,
    /// Degrees. Above 0 the right side turns away.
    pub tilt_y: Track,
    /// Stays in its place on the screen while the camera moves, as titles often do.
    pub pinned: bool,
    pub flip_x: bool,
    pub flip_y: bool,
    pub blend: Blend,
    pub effects: Vec<Effect>,
    /// Playback rate of video and audio.
    pub speed: f32,
    /// Speed that changes inside the clip, on top of `speed`. Empty when it does not.
    pub pace: Vec<Pace>,
    /// Plays video and audio backwards.
    pub reverse: bool,
    /// Holds a video at this many seconds into its file.
    pub freeze: Option<f32>,
    /// How much steady background noise is taken out of the sound, 0 to 1.
    pub denoise: f32,
    /// Changes to the voice and tone of the sound.
    pub tone: Tone,
    /// How far this sound goes down while the others are heard, 0 to 1. For music under speech.
    pub duck: f32,
    pub crop: Crop,
    /// Seconds over which the picture and sound appear and disappear.
    pub fade_in: f32,
    pub fade_out: f32,
    pub style: Style,
    pub text_style: TextStyle,
    /// A line that the text runs along instead of a straight one.
    pub text_path: Option<TextPath>,
    /// Moves with the sound of the project.
    pub react: Option<crate::React>,
    /// What the sound does to it at the moment that is drawn. Never saved.
    #[serde(skip)]
    pub push: crate::Push,
    /// What the shape turns into and when, in order of time. Only for a rect, ellipse or shape.
    pub morphs: Vec<crate::Morph>,
    /// How far the text has moved along that line, 1 for its whole length.
    pub along: Track,
    pub gradient: Option<Gradient>,
    pub mask: Option<Mask>,
    /// A mask of any shape, besides `mask`.
    pub outline: Option<Outline>,
    /// Parts rubbed out of the picture, in the order they were made.
    pub erased: Vec<Wipe>,
    /// Where the people are in a picture or video, to take out what is behind them.
    pub cutout: Option<Cutout>,
    /// Smoother skin on the faces and bodies in a picture or video.
    pub skin: Option<Skin>,
    pub transition_in: Option<Transition>,
    pub transition_out: Option<Transition>,
    pub motion: Option<Motion>,
}

impl Default for Layer {
    fn default() -> Self {
        Self {
            id: 0,
            name: String::new(),
            content: Content::default(),
            start: 0.0,
            end: 1.0,
            visible: true,
            track: 0,
            group: 0,
            follows: 0,
            parent: None,
            locked: false,
            muted: false,
            x: Track::fixed(0.0),
            y: Track::fixed(0.0),
            scale: Track::fixed(1.0),
            rotation: Track::fixed(0.0),
            opacity: Track::fixed(1.0),
            volume: Track::fixed(1.0),
            z: Track::fixed(0.0),
            tilt_x: Track::fixed(0.0),
            tilt_y: Track::fixed(0.0),
            pinned: false,
            flip_x: false,
            flip_y: false,
            blend: Blend::Normal,
            effects: Vec::new(),
            speed: 1.0,
            reverse: false,
            pace: Vec::new(),
            freeze: None,
            denoise: 0.0,
            tone: Tone::default(),
            duck: 0.0,
            crop: Crop::default(),
            fade_in: 0.0,
            fade_out: 0.0,
            style: Style::default(),
            text_style: TextStyle::default(),
            text_path: None,
            along: Track::fixed(0.0),
            react: None,
            push: crate::Push::default(),
            morphs: Vec::new(),
            gradient: None,
            mask: None,
            outline: None,
            erased: Vec::new(),
            cutout: None,
            skin: None,
            transition_in: None,
            transition_out: None,
            motion: None,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Align {
    Left,
    #[default]
    Center,
    Right,
}

/// What a sound is made to come through.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Voice {
    #[default]
    Plain,
    /// A telephone: only the middle of the sound.
    Phone,
    /// A robot without melody.
    Robot,
}

/// The tone of a video's or audio's sound. All zero leaves it as recorded.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct Tone {
    /// Low sounds such as drums, -20 to 20 decibels.
    pub bass: f32,
    /// Where speech is, -20 to 20 decibels.
    pub middle: f32,
    /// High sounds such as cymbals and the letter s, -20 to 20 decibels.
    pub treble: f32,
    /// Deeper (below 0) or higher (above 0), -12 to 12 semitones. The speed stays.
    pub pitch: f32,
    /// Makes loud and quiet parts more alike, 0 to 1. About 0.5 suits speech.
    pub even: f32,
    /// Repeats that fade, 0 to 1.
    pub echo: f32,
    /// Seconds between the repeats, 0.05 to 2; 0 means 0.3.
    pub echo_every: f32,
    /// The sound of a room, from a small one to a hall, 0 to 1.
    pub room: f32,
    pub voice: Voice,
}

impl Tone {
    pub(crate) fn check(&self) -> Result<(), String> {
        let within = |list: &[f32], most: f32| list.iter().all(|v| (-most..=most).contains(v));
        if !within(&[self.bass, self.middle, self.treble], 20.0) || !within(&[self.pitch], 12.0) {
            return Err("bass, middle and treble are -20 to 20, pitch -12 to 12".into());
        }
        let parts = [self.even, self.echo, self.room];
        if !parts.iter().all(|v| (0.0..=1.0).contains(v)) || !(0.0..=2.0).contains(&self.echo_every) {
            return Err("even, echo and room are 0 to 1, and echo_every 0 to 2 seconds".into());
        }
        Ok(())
    }
}

/// How text shows up, letter by letter or word by word, after its layer starts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Reveal {
    #[default]
    None,
    Letters,
    Words,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct TextStyle {
    pub bold: bool,
    pub align: Align,
    /// Line height as a multiple of the size, 0.8 to 4.
    pub line_height: f32,
    /// Colour of a box behind the text; empty for none.
    pub background: String,
    pub reveal: Reveal,
    /// How long the reveal takes.
    pub reveal_seconds: f32,
}

impl Default for TextStyle {
    fn default() -> Self {
        Self {
            bold: false,
            align: Align::Center,
            line_height: 1.7,
            background: String::new(),
            reveal: Reveal::None,
            reveal_seconds: 1.5,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PathShape {
    #[default]
    Arc,
    Circle,
    Wave,
    /// Through points of your own.
    Drawn,
}

impl PathShape {
    pub const ALL: [PathShape; 4] = [Self::Arc, Self::Circle, Self::Wave, Self::Drawn];
}

/// A line that a text runs along. The property `along` moves the text on it, 1 by the whole length of the line,
/// which is once around a circle.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct TextPath {
    pub shape: PathShape,
    /// For an arc: how many degrees of a circle the text takes, -360 to 360. Below 0 it bends the other way.
    pub bend: f32,
    /// Width of a circle or height of a wave, in pixels, 1 to 8000.
    pub size: f32,
    /// How many waves, 0.25 to 20.
    pub waves: f32,
    /// For a drawn line: 2 to 200 points as [x, y] in pixels from the middle of the layer.
    pub points: Vec<[f32; 2]>,
    /// On the other side of the line: inside a circle, or upside down.
    pub flip: bool,
}

impl Default for TextPath {
    fn default() -> Self {
        Self { shape: PathShape::Arc, bend: 120.0, size: 400.0, waves: 1.5, points: Vec::new(), flip: false }
    }
}

impl TextPath {
    pub fn check(&self) -> Result<(), String> {
        let fine = (-360.0..=360.0).contains(&self.bend)
            && (1.0..=8000.0).contains(&self.size)
            && (0.25..=20.0).contains(&self.waves);
        if !fine {
            return Err(
                "a line for text bends -360 to 360 degrees, is 1 to 8000 pixels large and has 0.25 to 20 waves".into(),
            );
        }
        let count = self.points.len();
        let near = self.points.iter().flatten().all(|v| (-20_000.0..=20_000.0).contains(v));
        if (self.shape == PathShape::Drawn && count < 2) || count > crate::outline::MOST || !near {
            return Err("a drawn line has 2 to 200 points, in pixels".into());
        }
        Ok(())
    }
}

/// Recolours text and shapes from one colour to another.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Gradient {
    pub from: String,
    pub to: String,
    /// Degrees: 0 runs left to right, 90 top to bottom.
    #[serde(default)]
    pub angle: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum MotionKind {
    Shake,
    Pulse,
    Float,
    Swing,
    Spin,
}

impl MotionKind {
    pub const ALL: [MotionKind; 5] = [Self::Shake, Self::Pulse, Self::Float, Self::Swing, Self::Spin];
}

/// A movement that repeats for as long as the layer shows.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Motion {
    pub kind: MotionKind,
    /// 0 to 1.
    pub amount: f32,
    /// Repeats per second, 0.05 to 10.
    pub speed: f32,
}

/// Outline and drop shadow, in pixels of the layer. Zero sizes draw nothing.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct Style {
    pub outline: f32,
    pub outline_color: String,
    pub shadow_x: f32,
    pub shadow_y: f32,
    pub shadow_blur: f32,
    /// A shadow is drawn when this has some opacity and the offset or blur is not zero.
    pub shadow_color: String,
}

impl Style {
    /// The same look on a picture `k` times the size.
    pub fn scaled(&self, k: f32) -> Self {
        Self {
            outline: self.outline * k,
            shadow_x: self.shadow_x * k,
            shadow_y: self.shadow_y * k,
            shadow_blur: self.shadow_blur * k,
            ..self.clone()
        }
    }
}

impl Default for Style {
    fn default() -> Self {
        Self {
            outline: 0.0,
            outline_color: "#000000".into(),
            shadow_x: 0.0,
            shadow_y: 0.0,
            shadow_blur: 0.0,
            shadow_color: "#000000aa".into(),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum MaskShape {
    #[default]
    Rect,
    Ellipse,
}

/// Shows only part of a layer. Position and size are fractions of the layer.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct Mask {
    pub shape: MaskShape,
    /// Centre.
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    /// Soft edge in pixels.
    pub feather: f32,
    pub invert: bool,
    /// Radius in pixels of a rectangle's corners.
    pub radius: f32,
}

impl Default for Mask {
    fn default() -> Self {
        Self {
            shape: MaskShape::Rect,
            x: 0.5,
            y: 0.5,
            width: 0.8,
            height: 0.8,
            feather: 0.0,
            invert: false,
            radius: 0.0,
        }
    }
}

/// One stroke of the eraser. Places are fractions of the layer's width and height from its top left corner,
/// before any crop.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Wipe {
    /// The line it follows, as [x, y].
    pub points: Vec<[f32; 2]>,
    /// As a fraction of the layer's width.
    pub width: f32,
    /// How soft its edge is, 0 to 1.
    #[serde(default)]
    pub soft: f32,
    /// Brings back what earlier strokes took away.
    #[serde(default)]
    pub restore: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum TransitionKind {
    Fade,
    /// The layer travels leftwards into place, or leftwards away.
    SlideLeft,
    SlideRight,
    SlideUp,
    SlideDown,
    Zoom,
    /// Revealed from the left edge.
    Wipe,
    /// Revealed by a growing circle.
    Circle,
    /// Grows past its size and settles.
    Bounce,
    /// Turns into place.
    Spin,
    /// Comes into focus.
    Blur,
    /// Revealed from the right edge.
    WipeLeft,
    /// Revealed from the bottom edge.
    WipeUp,
    /// Revealed from the top edge.
    WipeDown,
    /// Revealed in upright strips, like a blind.
    Strips,
    /// Revealed in scattered squares.
    Squares,
    /// Revealed from the middle to both sides.
    Open,
    /// Appears out of a white flash.
    Flash,
    /// Torn and split in colour, like a bad signal.
    Glitch,
}

impl TransitionKind {
    pub const ALL: [TransitionKind; 19] = [
        Self::Fade,
        Self::SlideLeft,
        Self::SlideRight,
        Self::SlideUp,
        Self::SlideDown,
        Self::Zoom,
        Self::Wipe,
        Self::Circle,
        Self::Bounce,
        Self::Spin,
        Self::Blur,
        Self::WipeLeft,
        Self::WipeUp,
        Self::WipeDown,
        Self::Strips,
        Self::Squares,
        Self::Open,
        Self::Flash,
        Self::Glitch,
    ];
}

/// How a layer appears or leaves. Overlap two clips to change from one to the other.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Transition {
    pub kind: TransitionKind,
    pub seconds: f32,
}

/// Part cut from each side, as a fraction of the width or height.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct Crop {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

impl Layer {
    /// Keeps the look on the canvas when its picture becomes `k` times as wide: everything that counts in
    /// pixels of the picture changes with it.
    pub(crate) fn rescale(&mut self, k: f32) {
        if k == 1.0 {
            return;
        }
        self.scale.value /= k;
        self.scale.keys.iter_mut().for_each(|key| key.v /= k);
        let s = self.style.scaled(k);
        self.style = Style {
            outline: s.outline.min(100.0),
            shadow_x: s.shadow_x.clamp(-500.0, 500.0),
            shadow_y: s.shadow_y.clamp(-500.0, 500.0),
            shadow_blur: s.shadow_blur.min(100.0),
            ..s
        };
        if let Some(m) = &mut self.mask {
            m.feather *= k;
            m.radius *= k;
        }
        if let Some(o) = &mut self.outline {
            o.feather = (o.feather * k).min(500.0);
        }
        if let Some(c) = &mut self.cutout {
            c.blur = (c.blur * k).min(100.0);
        }
        if let Some(m) = self.motion.as_mut().filter(|m| matches!(m.kind, MotionKind::Shake | MotionKind::Float)) {
            m.amount = (m.amount / k).min(1.0);
        }
        for e in &mut self.effects {
            match e {
                Effect::Blur { radius } | Effect::Glow { radius, .. } => *radius *= k,
                Effect::Pixelate { size } => *size *= k,
                Effect::RgbSplit { amount } => *amount *= k,
                _ => {}
            }
        }
    }

    pub fn active(&self, t: f32) -> bool {
        self.visible && t >= self.start && t < self.end
    }
    /// 0 to 1: how far the fades let the layer through at `t`.
    pub fn fade(&self, t: f32) -> f32 {
        let ramp = |since: f32, length: f32| if length > 0.0 { (since / length).clamp(0.0, 1.0) } else { 1.0 };
        ramp(t - self.start, self.fade_in).min(ramp(self.end - t, self.fade_out))
    }
    /// Seconds into the media file that show at `t`, or None for layers without a file that plays.
    pub fn source_time(&self, t: f32) -> Option<f32> {
        match &self.content {
            Content::Video { offset, .. } | Content::Audio { offset, .. } => {
                let since = if self.reverse { self.end - t } else { t - self.start };
                Some(self.freeze.unwrap_or_else(|| self.reaches(*offset, since)).max(0.0))
            }
            _ => None,
        }
    }
    /// Where in its file the clip gets to from second `from` after `seconds` on the timeline.
    pub fn reaches(&self, from: f32, seconds: f32) -> f32 {
        pace::reaches(&self.pace, from, seconds * self.speed)
    }
    /// Seconds on the timeline that the file takes from `a` to `b`.
    pub fn lasts(&self, a: f32, b: f32) -> f32 {
        pace::lasts(&self.pace, a, b) / self.speed
    }
    /// When second `s` of its file shows, which may be outside the layer. None for layers without a file that plays.
    pub fn place(&self, s: f32) -> Option<f32> {
        let (Content::Video { offset, .. } | Content::Audio { offset, .. }) = &self.content else { return None };
        let since = if s < *offset { -self.lasts(s, *offset) } else { self.lasts(*offset, s) };
        Some(if self.reverse { self.end - since } else { self.start + since })
    }
    /// The timeline row this layer is on.
    pub fn row(&self) -> u64 {
        if self.track == 0 {
            self.id
        } else {
            self.track
        }
    }
    pub fn is_media(&self) -> bool {
        matches!(self.content, Content::Video { .. } | Content::Audio { .. })
    }
    /// Loudness at `t`, before fades. 0 when nothing is heard.
    pub fn loudness(&self, t: f32) -> f32 {
        match &self.content {
            Content::Video { volume, .. } | Content::Audio { volume, .. } if !self.muted && self.freeze.is_none() => {
                (volume * self.volume.at(t)).clamp(0.0, 4.0)
            }
            _ => 0.0,
        }
    }
    pub fn track(&self, p: Prop) -> &Track {
        match p {
            Prop::X => &self.x,
            Prop::Y => &self.y,
            Prop::Scale => &self.scale,
            Prop::Rotation => &self.rotation,
            Prop::Opacity => &self.opacity,
            Prop::Volume => &self.volume,
            Prop::Z => &self.z,
            Prop::TiltX => &self.tilt_x,
            Prop::TiltY => &self.tilt_y,
            Prop::Along => &self.along,
        }
    }
    pub fn track_mut(&mut self, p: Prop) -> &mut Track {
        match p {
            Prop::X => &mut self.x,
            Prop::Y => &mut self.y,
            Prop::Scale => &mut self.scale,
            Prop::Rotation => &mut self.rotation,
            Prop::Opacity => &mut self.opacity,
            Prop::Volume => &mut self.volume,
            Prop::Z => &mut self.z,
            Prop::TiltX => &mut self.tilt_x,
            Prop::TiltY => &mut self.tilt_y,
            Prop::Along => &mut self.along,
        }
    }
}

/// The people of a picture or video, from a grey file that is white where they are.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Cutout {
    pub path: String,
    /// The seconds of the layer's file that the grey file covers.
    #[serde(default)]
    pub from: f32,
    #[serde(default)]
    pub to: f32,
    /// 0 takes the background out; more keeps it and blurs it by this many pixels, up to 100.
    #[serde(default)]
    pub blur: f32,
    /// -1 to 1: cuts closer to the person, or leaves more around.
    #[serde(default)]
    pub edge: f32,
}

/// Retouched skin in a picture or video, from a grey file that is white where the skin is:
/// without hair, eyes, lips and clothes. Shapes never change.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Skin {
    pub path: String,
    /// The seconds of the layer's file that the grey file covers.
    #[serde(default)]
    pub from: f32,
    #[serde(default)]
    pub to: f32,
    /// 0 to 1: how much small marks and wrinkles are softened.
    #[serde(default = "Skin::smooth")]
    pub smooth: f32,
    /// 0 to 1: how much red and pale patches come close to the colour around them.
    #[serde(default = "Skin::even")]
    pub even: f32,
    /// -1 to 1: darker or lighter skin light.
    #[serde(default = "Skin::light")]
    pub light: f32,
}

impl Skin {
    pub fn smooth() -> f32 {
        0.45
    }
    pub fn even() -> f32 {
        0.3
    }
    pub fn light() -> f32 {
        0.1
    }
}

/// What a layer shows. File paths are relative to the project's folder, or absolute.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Content {
    Rect {
        width: f32,
        height: f32,
        color: String,
        #[serde(default)]
        radius: f32,
    },
    Ellipse {
        width: f32,
        height: f32,
        color: String,
    },
    Text {
        text: String,
        size: f32,
        color: String,
        /// A font family. Empty means Cairo. See the project's `fonts` list.
        #[serde(default)]
        font: String,
    },
    Shape {
        kind: ShapeKind,
        width: f32,
        height: f32,
        color: String,
    },
    /// Freehand lines on an area of this size.
    Drawing {
        width: f32,
        height: f32,
        strokes: Vec<Stroke>,
    },
    /// Snow, rain, sparks and the like, moving over an area.
    Particles(Particles),
    /// Numbers as columns, bars, a line or a pie.
    Chart(Chart),
    /// Words and numbers in rows and columns.
    Table(Table),
    /// A code to be read with a phone's camera.
    Qr(Qr),
    /// Sound as bars, a line or a circle that move with it.
    Wave(crate::Wave),
    /// Draws nothing. Other layers go along with it as their parent.
    Control {},
    Image {
        path: String,
    },
    Video {
        path: String,
        #[serde(default)]
        offset: f32,
        #[serde(default = "one")]
        volume: f32,
    },
    Audio {
        path: String,
        #[serde(default)]
        offset: f32,
        #[serde(default = "one")]
        volume: f32,
    },
}

impl Content {
    /// Name of the font of its words, if it has any.
    pub fn font(&self) -> Option<&str> {
        match self {
            Content::Text { font, .. } | Content::Chart(Chart { font, .. }) | Content::Table(Table { font, .. }) => {
                Some(font)
            }
            _ => None,
        }
    }

    pub fn font_mut(&mut self) -> Option<&mut String> {
        match self {
            Content::Text { font, .. } | Content::Chart(Chart { font, .. }) | Content::Table(Table { font, .. }) => {
                Some(font)
            }
            _ => None,
        }
    }

    /// Colour of its words.
    pub(crate) fn ink(&self) -> Option<&String> {
        match self {
            Content::Text { color: ink, .. }
            | Content::Chart(Chart { ink, .. })
            | Content::Table(Table { ink, .. }) => Some(ink),
            _ => None,
        }
    }

    pub(crate) fn ink_mut(&mut self) -> Option<&mut String> {
        match self {
            Content::Text { color: ink, .. }
            | Content::Chart(Chart { ink, .. })
            | Content::Table(Table { ink, .. }) => Some(ink),
            _ => None,
        }
    }

    /// Its own ground below its words.
    pub(crate) fn board(&self) -> Option<&String> {
        match self {
            Content::Chart(Chart { board, .. }) | Content::Table(Table { board, .. }) => Some(board),
            _ => None,
        }
    }
}

impl Layer {
    /// Seconds in which its words or numbers appear. 0 if they are there at once.
    pub fn appears(&self) -> f32 {
        match &self.content {
            Content::Text { .. } if self.text_style.reveal != Reveal::None => self.text_style.reveal_seconds,
            Content::Chart(c) => c.grow,
            Content::Table(c) => c.grow,
            _ => 0.0,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ParticleKind {
    #[default]
    Snow,
    Rain,
    /// Glowing, rising from below.
    Sparks,
    /// Coloured paper; it brings its own colours.
    Confetti,
    /// Glimmers that come and go.
    Dust,
    Bubbles,
    Smoke,
}

impl ParticleKind {
    pub const ALL: [ParticleKind; 7] =
        [Self::Snow, Self::Rain, Self::Sparks, Self::Confetti, Self::Dust, Self::Bubbles, Self::Smoke];
}

/// Many small things that move by themselves. Give it the size of the canvas to fill it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct Particles {
    pub kind: ParticleKind,
    pub width: f32,
    pub height: f32,
    pub color: String,
    /// 0 to 1.
    pub amount: f32,
    /// 1 is usual, 0 stands still, up to 5.
    pub speed: f32,
    /// 1 is usual, 0.1 to 5.
    pub size: f32,
    /// Sideways, -2 to 2; 1 goes as far to the right as down.
    pub wind: f32,
    /// Another number spreads them differently.
    pub seed: u32,
}

impl Default for Particles {
    fn default() -> Self {
        Self {
            kind: ParticleKind::Snow,
            width: 1920.0,
            height: 1080.0,
            color: "#ffffff".into(),
            amount: 0.4,
            speed: 1.0,
            size: 1.0,
            wind: 0.1,
            seed: 1,
        }
    }
}

impl Default for Content {
    fn default() -> Self {
        Content::Rect { width: 300.0, height: 180.0, color: "#ffffff".into(), radius: 0.0 }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ShapeKind {
    Triangle,
    Diamond,
    Hexagon,
    Star,
    Heart,
    Arrow,
    Bubble,
    Line,
}

impl ShapeKind {
    pub const ALL: [ShapeKind; 8] =
        [Self::Triangle, Self::Diamond, Self::Hexagon, Self::Star, Self::Heart, Self::Arrow, Self::Bubble, Self::Line];
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Stroke {
    pub color: String,
    pub width: f32,
    /// x and y pairs from the area's top left corner.
    pub points: Vec<[f32; 2]>,
}

fn one() -> f32 {
    1.0
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Blend {
    #[default]
    Normal,
    Multiply,
    Screen,
    Overlay,
    Add,
    Darken,
    Lighten,
    ColorDodge,
    ColorBurn,
    HardLight,
    SoftLight,
    Difference,
    Exclusion,
    Hue,
    Saturation,
    Color,
    Luminosity,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Effect {
    /// -1 to 1.
    Brightness {
        amount: f32,
    },
    /// -1 to 1.
    Contrast {
        amount: f32,
    },
    /// -1 (grey) to 1.
    Saturation {
        amount: f32,
    },
    Invert,
    /// Pixels.
    Blur {
        radius: f32,
    },
    Tint {
        color: String,
        amount: f32,
    },
    /// Makes pixels near `color` transparent (green screen). Tolerance 0 to 1.
    ChromaKey {
        color: String,
        tolerance: f32,
    },
    /// 0 to 1.
    Sepia {
        amount: f32,
    },
    /// Turns the colours around the colour wheel.
    Hue {
        degrees: f32,
    },
    /// -1 (cool) to 1 (warm).
    Temperature {
        amount: f32,
    },
    /// Darkens the corners, 0 to 1.
    Vignette {
        amount: f32,
    },
    /// Block size in pixels.
    Pixelate {
        size: f32,
    },
    /// 0 to 1.
    Sharpen {
        amount: f32,
    },
    /// Light spilling from bright parts. Radius in pixels, amount 0 to 2.
    Glow {
        radius: f32,
        amount: f32,
    },
    /// Film grain, 0 to 1.
    Grain {
        amount: f32,
    },
    /// Splits red and blue sideways, in pixels.
    RgbSplit {
        amount: f32,
    },
    /// Lifts or lowers each range of brightness, -1 to 1.
    Levels {
        shadows: f32,
        midtones: f32,
        highlights: f32,
    },
    /// Curves for all colours together and then for each. Points are [from, to], 0 to 1, such as
    /// [[0, 0], [0.5, 0.7], [1, 1]] to lift the middle. Leave a curve out to change nothing.
    Curves {
        #[serde(default)]
        all: Curve,
        #[serde(default)]
        red: Curve,
        #[serde(default)]
        green: Curve,
        #[serde(default)]
        blue: Curve,
    },
    /// Colours from a 3D `.cube` file, amount 0 to 1.
    Lut {
        path: String,
        amount: f32,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Prop {
    X,
    Y,
    Scale,
    Rotation,
    Opacity,
    /// Multiplies the loudness of video and audio.
    Volume,
    /// Pixels further from the camera; below 0 is nearer. Far layers look smaller and move less with the camera.
    Z,
    /// Degrees. Above 0 the top leans away.
    TiltX,
    /// Degrees. Above 0 the right side turns away.
    TiltY,
    /// How far a text has moved along its line, 1 for the whole length or once around a circle.
    Along,
}

impl Prop {
    pub const ALL: [Prop; 10] = [
        Prop::X,
        Prop::Y,
        Prop::Scale,
        Prop::Rotation,
        Prop::Opacity,
        Prop::Volume,
        Prop::Z,
        Prop::TiltX,
        Prop::TiltY,
        Prop::Along,
    ];
    /// Those that only matter with depth.
    pub const DEPTH: [Prop; 3] = [Prop::Z, Prop::TiltX, Prop::TiltY];
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Ease {
    Linear,
    EaseIn,
    EaseOut,
    #[default]
    EaseInOut,
    Back,
    Hold,
    /// The user's own curve: x and y of its two handles, as in a CSS cubic-bezier.
    /// x is 0 to 1, y is -1 to 2.
    Curve([f32; 4]),
}

impl Ease {
    pub fn apply(self, t: f32) -> f32 {
        match self {
            Ease::Linear => t,
            Ease::EaseIn => t * t * t,
            Ease::EaseOut => 1.0 - (1.0 - t).powi(3),
            Ease::EaseInOut => t * t * (3.0 - 2.0 * t),
            Ease::Back => {
                let u = t - 1.0;
                1.0 + 2.70158 * u * u * u + 1.70158 * u * u
            }
            Ease::Hold => 0.0,
            Ease::Curve([x1, y1, x2, y2]) => {
                let at = |a: f32, b: f32, u: f32| {
                    let v = 1.0 - u;
                    3.0 * v * v * u * a + 3.0 * v * u * u * b + u * u * u
                };
                // x only grows along the curve, so halving finds the place.
                let (mut lo, mut hi) = (0.0, 1.0);
                for _ in 0..20 {
                    let mid = (lo + hi) / 2.0;
                    if at(x1, x2, mid) < t {
                        lo = mid;
                    } else {
                        hi = mid;
                    }
                }
                at(y1, y2, (lo + hi) / 2.0)
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Key {
    /// Seconds on the project timeline.
    pub t: f32,
    pub v: f32,
    /// Shapes the movement from this key to the next.
    #[serde(default)]
    pub ease: Ease,
}

/// A value that is constant, or animated once it has keys.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Track {
    pub value: f32,
    #[serde(default)]
    pub keys: Vec<Key>,
}

impl Track {
    pub fn fixed(value: f32) -> Self {
        Self { value, keys: Vec::new() }
    }
    pub fn at(&self, t: f32) -> f32 {
        let (Some(first), Some(last)) = (self.keys.first(), self.keys.last()) else {
            return self.value;
        };
        if t <= first.t {
            return first.v;
        }
        if t >= last.t {
            return last.v;
        }
        let i = self.keys.partition_point(|k| k.t <= t);
        let (a, b) = (self.keys[i - 1], self.keys[i]);
        a.v + (b.v - a.v) * a.ease.apply((t - a.t) / (b.t - a.t))
    }
    /// Adds a key, replacing one at the same moment.
    pub fn set_key(&mut self, key: Key) {
        self.keys.retain(|k| (k.t - key.t).abs() > 1e-3);
        let i = self.keys.partition_point(|k| k.t < key.t);
        self.keys.insert(i, key);
    }
}

/// Fonts that come with the program, all with Arabic and Latin letters.
pub const FONTS: [&str; 5] = ["Cairo", "Tajawal", "Amiri", "Lalezar", "Reem Kufi"];
