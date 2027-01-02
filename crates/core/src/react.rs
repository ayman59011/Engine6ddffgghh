//! Layers that move with sound, and sound drawn as a picture.
use crate::parse_color;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Which part of a sound counts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Part {
    /// How loud all of it is.
    #[default]
    Whole,
    /// Drums and bass.
    Bass,
    /// Cymbals and hisses.
    Treble,
}

impl Part {
    pub const ALL: [Part; 3] = [Self::Whole, Self::Bass, Self::Treble];
}

/// How a layer moves with sound. Each amount is what is added when the sound is loudest, and 0 leaves it out.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct React {
    /// The audio or video layer to follow, even if it is muted. 0 for all that is heard.
    pub sound: u64,
    pub part: Part,
    /// 0 follows every beat sharply, 1 flows slowly.
    pub smooth: f32,
    /// Grows by this part of its size, -0.9 to 3.
    pub size: f32,
    /// How much of it fades while it is quiet, 0 to 1.
    pub opacity: f32,
    /// 0 to 2.
    pub glow: f32,
    /// Degrees, -360 to 360.
    pub turn: f32,
}

impl Default for React {
    fn default() -> Self {
        Self { sound: 0, part: Part::Bass, smooth: 0.3, size: 0.25, opacity: 0.0, glow: 0.0, turn: 0.0 }
    }
}

impl React {
    pub(crate) fn check(&self) -> Result<(), String> {
        let fine = (0.0..=1.0).contains(&self.smooth)
            && (-0.9..=3.0).contains(&self.size)
            && (0.0..=1.0).contains(&self.opacity)
            && (0.0..=2.0).contains(&self.glow)
            && (-360.0..=360.0).contains(&self.turn);
        fine.then_some(()).ok_or_else(|| {
            "with sound a layer grows -0.9 to 3, fades 0 to 1, glows 0 to 2 and turns -360 to 360; smooth is 0 to 1"
                .into()
        })
    }
}

/// What the sound does to a layer at the moment that is drawn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Push {
    pub scale: f32,
    pub turn: f32,
    pub opacity: f32,
    pub glow: f32,
}

impl Default for Push {
    fn default() -> Self {
        Self { scale: 1.0, turn: 0.0, opacity: 1.0, glow: 0.0 }
    }
}

impl React {
    /// `level` is how loud it is, 0 to 1.
    pub fn push(&self, level: f32) -> Push {
        Push {
            scale: 1.0 + self.size * level,
            turn: self.turn * level,
            opacity: 1.0 - self.opacity * (1.0 - level),
            // In steps, so that a picture is not made anew for what cannot be seen.
            glow: (self.glow * level * 40.0).round() / 40.0,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum WaveKind {
    /// A bar for each pitch, the lowest at the left.
    #[default]
    Bars,
    /// The same bars, growing up and down from the middle.
    Mirror,
    /// The sound itself as a line.
    Line,
    /// Bars around a circle.
    Circle,
}

impl WaveKind {
    pub const ALL: [WaveKind; 4] = [Self::Bars, Self::Mirror, Self::Line, Self::Circle];
}

/// Sound as a picture that moves with it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct Wave {
    pub kind: WaveKind,
    /// The audio or video layer to show, even if it is muted. 0 for all that is heard.
    pub sound: u64,
    pub width: f32,
    pub height: f32,
    pub color: String,
    /// How many bars, 4 to 128.
    pub count: u32,
    /// 0 follows every beat sharply, 1 flows slowly.
    pub smooth: f32,
}

impl Default for Wave {
    fn default() -> Self {
        Self {
            kind: WaveKind::Bars,
            sound: 0,
            width: 800.0,
            height: 300.0,
            color: "#ffffff".into(),
            count: 32,
            smooth: 0.3,
        }
    }
}

impl Wave {
    pub(crate) fn check(&self) -> Result<(), String> {
        if !(4..=128).contains(&self.count) || !(0.0..=1.0).contains(&self.smooth) {
            return Err("a sound wave has 4 to 128 bars, and smooth is 0 to 1".into());
        }
        parse_color(&self.color).map(|_| ()).ok_or_else(|| format!("bad colour {}", self.color))
    }
}
