//! Charts, tables and QR codes: numbers and words that are drawn for the user.
use crate::parse_color;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Colours that stay apart for every kind of sight, in this order: on light grounds, then on dark ones.
const ON_LIGHT: [&str; 8] = ["#257de0", "#f47230", "#00b894", "#f2a600", "#ee7fac", "#008a17", "#6a4ce2", "#ec4647"];
const ON_DARK: [&str; 8] = ["#338ced", "#e76624", "#00a888", "#d28e05", "#e24d8b", "#0aac23", "#9887ef", "#eb6263"];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ChartKind {
    /// Upright, to compare a few things.
    #[default]
    Columns,
    /// Lying down, better for long names.
    Bars,
    /// A change over time.
    Line,
    /// Parts of a whole, from the first series.
    Pie,
    Ring,
}

impl ChartKind {
    pub const ALL: [ChartKind; 5] = [Self::Columns, Self::Bars, Self::Line, Self::Pie, Self::Ring];

    pub fn is_round(self) -> bool {
        matches!(self, Self::Pie | Self::Ring)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct Series {
    /// Shown above the chart when there is more than one.
    pub name: String,
    /// One for each of the chart's names.
    pub values: Vec<f64>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct Chart {
    pub kind: ChartKind,
    pub width: f32,
    pub height: f32,
    /// What each column, point or part is.
    pub names: Vec<String>,
    /// 1 to 8 sets of numbers.
    pub series: Vec<Series>,
    /// Of each series, or of each part of a pie. Those left out get good colours of their own.
    pub colors: Vec<String>,
    /// Colour of the words. Use a light one on a dark ground.
    pub ink: String,
    /// Colour behind the chart. Empty for none.
    pub board: String,
    /// Empty means Cairo.
    pub font: String,
    /// Size of the letters.
    pub size: f32,
    /// Writes the numbers on the chart.
    pub values: bool,
    /// After each number, such as % or a currency.
    pub unit: String,
    /// Writes ١٢٣ in place of 123.
    pub arabic_digits: bool,
    pub right_to_left: bool,
    /// Seconds in which it grows from nothing. 0 shows it at once.
    pub grow: f32,
}

impl Default for Chart {
    fn default() -> Self {
        Self {
            kind: ChartKind::Columns,
            width: 800.0,
            height: 500.0,
            names: Vec::new(),
            series: Vec::new(),
            colors: Vec::new(),
            ink: "#ffffff".into(),
            board: String::new(),
            font: String::new(),
            size: 26.0,
            values: true,
            unit: String::new(),
            arabic_digits: false,
            right_to_left: false,
            grow: 1.2,
        }
    }
}

impl Chart {
    /// Whether the chart is meant for a dark ground.
    fn on_dark(&self) -> bool {
        let Some([r, g, b, _]) = parse_color(&self.ink) else { return true };
        r as u32 * 3 + g as u32 * 6 + b as u32 > 1280
    }

    /// Colour of a series or part.
    pub fn color(&self, i: usize) -> String {
        let ready = if self.on_dark() { ON_DARK } else { ON_LIGHT };
        self.colors.get(i).filter(|c| parse_color(c).is_some()).cloned().unwrap_or_else(|| ready[i % 8].into())
    }

    pub(crate) fn put_brand(&mut self, own: &[[u8; 4]]) {
        // A colour that would not be seen on the ground is left out.
        let ground = if self.on_dark() { [28, 30, 38, 255] } else { [255; 4] };
        let seen = own.iter().filter(|c| crate::brand::contrast(**c, ground) > 1.6);
        self.colors = seen.map(|[r, g, b, _]| format!("#{r:02x}{g:02x}{b:02x}")).collect();
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct Table {
    pub width: f32,
    /// The cells of each row. Short rows are filled with empty ones.
    pub rows: Vec<Vec<String>>,
    /// The first row names the columns.
    pub header: bool,
    /// Ground of the first row.
    pub color: String,
    /// Colour of the words.
    pub ink: String,
    /// Colour behind the table. Empty for none.
    pub board: String,
    /// Empty means Cairo.
    pub font: String,
    pub size: f32,
    /// Writes ١٢٣ in place of 123.
    pub arabic_digits: bool,
    pub right_to_left: bool,
    /// Seconds in which the rows appear one after another. 0 shows them at once.
    pub grow: f32,
}

impl Default for Table {
    fn default() -> Self {
        Self {
            width: 800.0,
            rows: Vec::new(),
            header: true,
            color: "#257de0".into(),
            ink: "#ffffff".into(),
            board: "#1c1e26".into(),
            font: String::new(),
            size: 28.0,
            arabic_digits: false,
            right_to_left: false,
            grow: 1.0,
        }
    }
}

/// A code that phones read with their camera. Keep it dark on light, with nothing over it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct Qr {
    /// A link or any words.
    pub text: String,
    /// Width and height.
    pub size: f32,
    pub color: String,
    pub back: String,
}

impl Default for Qr {
    fn default() -> Self {
        Self { text: String::new(), size: 400.0, color: "#111111".into(), back: "#ffffff".into() }
    }
}

const MOST_NAMES: usize = 200;
const MOST_WORDS: usize = 300;

fn colour(c: &str, may_be_empty: bool) -> Result<(), String> {
    if (may_be_empty && c.is_empty()) || parse_color(c).is_some() {
        Ok(())
    } else {
        Err(format!("bad colour {c}"))
    }
}

fn plain(size: f32, grow: f32, font: &str) -> Result<(), String> {
    if !(4.0..=400.0).contains(&size) || !(0.0..=30.0).contains(&grow) || font.len() > 100 {
        return Err("letters have a size of 4 to 400, and growing takes 0 to 30 seconds".into());
    }
    Ok(())
}

impl Chart {
    pub(crate) fn check(&self) -> Result<(), String> {
        plain(self.size, self.grow, &self.font)?;
        if self.names.is_empty() || self.names.len() > MOST_NAMES || !(1..=8).contains(&self.series.len()) {
            return Err(format!("a chart has 1 to {MOST_NAMES} names and 1 to 8 series"));
        }
        for s in &self.series {
            if s.values.len() != self.names.len() || !s.values.iter().all(|v| v.is_finite() && v.abs() < 1e15) {
                return Err("each series needs one number for each name".into());
            }
        }
        let words = self.names.iter().chain(self.series.iter().map(|s| &s.name)).chain([&self.unit]);
        if words.into_iter().any(|w| w.len() > MOST_WORDS) {
            return Err("a name in the chart is too long".into());
        }
        self.colors.iter().try_for_each(|c| colour(c, false))?;
        colour(&self.ink, false)?;
        colour(&self.board, true)
    }
}

impl Table {
    pub fn columns(&self) -> usize {
        self.rows.iter().map(Vec::len).max().unwrap_or(0)
    }

    pub(crate) fn check(&self) -> Result<(), String> {
        plain(self.size, self.grow, &self.font)?;
        if self.rows.len() > 60 || !(1..=20).contains(&self.columns()) {
            return Err("a table has 1 to 60 rows and 1 to 20 columns".into());
        }
        if self.rows.iter().flatten().any(|w| w.len() > MOST_WORDS) {
            return Err("a cell of the table is too long".into());
        }
        colour(&self.color, false)?;
        colour(&self.ink, false)?;
        colour(&self.board, true)
    }
}

impl Qr {
    pub(crate) fn check(&self) -> Result<(), String> {
        if self.text.len() > 1200 {
            return Err("a QR code holds at most 1200 bytes".into());
        }
        let (Some(a), Some(b)) = (parse_color(&self.color), parse_color(&self.back)) else {
            return Err("bad colour in the QR code".into());
        };
        if crate::brand::contrast(a, b) < 3.0 || crate::brand::contrast(a, [0; 4]) > crate::brand::contrast(b, [0; 4]) {
            return Err("a QR code must be dark on a light ground, or phones cannot read it".into());
        }
        Ok(())
    }
}
