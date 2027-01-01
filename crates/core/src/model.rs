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
            next_id: 1,
        }
    }
}

impl Project {
    pub fn layer(&self, id: u64) -> Option<&Layer> {
        self.layers.iter().find(|l| l.id == id)
    }
    pub fn frame_count(&self) -> u32 {
        (self.duration * self.fps as f32).round().max(1.0) as u32
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Layer {
    pub id: u64,
    pub name: String,
    pub content: Content,
    pub start: f32,
    pub end: f32,
    pub visible: bool,
    /// Centre of the layer on the canvas, in pixels.
    pub x: Track,
    pub y: Track,
    pub scale: Track,
    /// Degrees, clockwise.
    pub rotation: Track,
    /// 0 to 1.
    pub opacity: Track,
    pub blend: Blend,
    pub effects: Vec<Effect>,
    /// Playback rate of video and audio.
    #[serde(default = "one")]
    pub speed: f32,
    #[serde(default)]
    pub crop: Crop,
    /// Seconds over which the picture and sound appear and disappear.
    #[serde(default)]
    pub fade_in: f32,
    #[serde(default)]
    pub fade_out: f32,
    #[serde(default)]
    pub style: Style,
    #[serde(default)]
    pub mask: Option<Mask>,
    #[serde(default)]
    pub transition_in: Option<Transition>,
    #[serde(default)]
    pub transition_out: Option<Transition>,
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
}

impl Default for Mask {
    fn default() -> Self {
        Self { shape: MaskShape::Rect, x: 0.5, y: 0.5, width: 0.8, height: 0.8, feather: 0.0, invert: false }
    }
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
}

impl TransitionKind {
    pub const ALL: [TransitionKind; 8] = [
        Self::Fade,
        Self::SlideLeft,
        Self::SlideRight,
        Self::SlideUp,
        Self::SlideDown,
        Self::Zoom,
        Self::Wipe,
        Self::Circle,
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
                Some(((t - self.start) * self.speed + offset).max(0.0))
            }
            _ => None,
        }
    }
    pub fn track(&self, p: Prop) -> &Track {
        match p {
            Prop::X => &self.x,
            Prop::Y => &self.y,
            Prop::Scale => &self.scale,
            Prop::Rotation => &self.rotation,
            Prop::Opacity => &self.opacity,
        }
    }
    pub fn track_mut(&mut self, p: Prop) -> &mut Track {
        match p {
            Prop::X => &mut self.x,
            Prop::Y => &mut self.y,
            Prop::Scale => &mut self.scale,
            Prop::Rotation => &mut self.rotation,
            Prop::Opacity => &mut self.opacity,
        }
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
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Prop {
    X,
    Y,
    Scale,
    Rotation,
    Opacity,
}

impl Prop {
    pub const ALL: [Prop; 5] = [Prop::X, Prop::Y, Prop::Scale, Prop::Rotation, Prop::Opacity];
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
}

impl Ease {
    fn apply(self, t: f32) -> f32 {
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
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Key {
    /// Seconds on the project timeline.
    pub t: f32,
    pub v: f32,
    /// Shapes the movement from this key to the next.
    pub ease: Ease,
}

/// A value that is constant, or animated once it has keys.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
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
