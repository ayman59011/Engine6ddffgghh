//! Shapes that turn into other shapes.
use crate::model::*;
use crate::{outline, parse_color};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Most changes of one layer.
pub const MOST: usize = 50;

/// An outline without holes, which fills the width and height it is given.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "form", rename_all = "snake_case")]
pub enum Form {
    Rect {
        #[serde(default)]
        radius: f32,
    },
    Ellipse,
    Shape {
        kind: ShapeKind,
    },
    /// A smooth closed line through 3 to 200 points, as fractions of the width and height from the top left corner.
    Drawn {
        points: Vec<[f32; 2]>,
    },
}

/// A rectangle, ellipse or ready shape turns into another outline, size and colour.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Morph {
    /// When it begins, in seconds on the project timeline.
    pub t: f32,
    /// How long it takes, 0 to 60.
    #[serde(default = "second")]
    pub seconds: f32,
    /// What it turns into.
    pub into: Form,
    pub width: f32,
    pub height: f32,
    /// Empty keeps the colour.
    #[serde(default)]
    pub color: String,
    #[serde(default)]
    pub ease: Ease,
}

fn second() -> f32 {
    1.0
}

/// What a shape looks like at one moment.
#[derive(Clone, Debug, PartialEq)]
pub struct Figure {
    pub form: Form,
    pub size: [f32; 2],
    pub color: String,
}

/// On the way from one look to another: 0 is the first and 1 the second.
#[derive(Clone, Debug, PartialEq)]
pub struct Between {
    pub from: Figure,
    pub to: Figure,
    pub way: f32,
}

impl Content {
    /// Its outline, if it is one that can turn into another.
    pub fn figure(&self) -> Option<Figure> {
        let (form, width, height, color) = match self {
            Content::Rect { width, height, color, radius } => (Form::Rect { radius: *radius }, width, height, color),
            Content::Ellipse { width, height, color } => (Form::Ellipse, width, height, color),
            Content::Shape { kind, width, height, color } => (Form::Shape { kind: *kind }, width, height, color),
            _ => return None,
        };
        Some(Figure { form, size: [*width, *height], color: color.clone() })
    }
}

impl Morph {
    pub(crate) fn check(&self) -> Result<(), String> {
        let side = |v: f32| (1.0..=8192.0).contains(&v);
        if !side(self.width) || !side(self.height) {
            return Err("shape size is out of range".into());
        }
        if !self.t.is_finite() || !(0.0..=60.0).contains(&self.seconds) {
            return Err("a shape changes within 0 to 60 seconds".into());
        }
        if !self.color.is_empty() && parse_color(&self.color).is_none() {
            return Err(format!("bad colour {}", self.color));
        }
        if let Form::Rect { radius } = self.into {
            if !radius.is_finite() {
                return Err("the corners must be a number".into());
            }
        }
        let Form::Drawn { points } = &self.into else { return Ok(()) };
        let near = points.iter().flatten().all(|v| (-5.0..=6.0).contains(v));
        if !(3..=outline::MOST).contains(&points.len()) || !near {
            return Err("a drawn shape has 3 to 200 points, as fractions of its size".into());
        }
        Ok(())
    }
}

impl Layer {
    /// What its shape is turning from and into at a moment, or None while it is still the first one.
    pub fn between(&self, t: f32) -> Option<Between> {
        let next = self.morphs.partition_point(|m| m.t <= t);
        let m = self.morphs.get(next.checked_sub(1)?)?;
        let first = self.content.figure()?;
        let after = |i: usize| {
            let m = &self.morphs[i];
            let kept = self.morphs[..=i].iter().rev().map(|m| &m.color).find(|c| !c.is_empty());
            Figure { form: m.into.clone(), size: [m.width, m.height], color: kept.unwrap_or(&first.color).clone() }
        };
        let to = after(next - 1);
        let passed = if m.seconds > 0.0 { ((t - m.t) / m.seconds).min(1.0) } else { 1.0 };
        let way = if passed < 1.0 { m.ease.apply(passed) } else { 1.0 };
        let from = if next > 1 { after(next - 2) } else { first };
        Some(Between { from, to, way })
    }
}
