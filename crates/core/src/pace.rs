//! Speed that changes inside a clip. The points sit on seconds of the file, not of the timeline,
//! so cutting, trimming and moving a clip leave them alone.
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// The speed at a moment of the file. Between two points it changes evenly.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Pace {
    /// Seconds into the media file.
    pub at: f32,
    /// 0.25 to 4.
    pub speed: f32,
}

pub const MOST: usize = 8;

pub fn check(points: &[Pace]) -> Result<(), String> {
    let fits = |p: &Pace| p.at.is_finite() && p.at >= 0.0 && (0.25..=4.0).contains(&p.speed);
    if points.len() == 1 || points.len() > MOST || !points.iter().all(fits) {
        return Err(format!("give 2 to {MOST} points with a speed of 0.25 to 4, or none"));
    }
    if points.windows(2).any(|w| w[1].at - w[0].at < 0.02) {
        return Err("the points must be in order and apart".into());
    }
    Ok(())
}

/// The speed at second `s` of the file.
pub fn speed(points: &[Pace], s: f32) -> f32 {
    let (Some(first), Some(last)) = (points.first(), points.last()) else { return 1.0 };
    for w in points.windows(2) {
        if s > w[0].at && s < w[1].at {
            return w[0].speed + (w[1].speed - w[0].speed) * (s - w[0].at) / (w[1].at - w[0].at);
        }
    }
    if s <= first.at {
        first.speed
    } else if s >= last.at {
        last.speed
    } else {
        points.iter().find(|p| p.at == s).map_or(1.0, |p| p.speed)
    }
}

/// Seconds needed to play from the first point to second `s` of the file; negative before it.
fn taken(points: &[Pace], s: f64) -> f64 {
    let (Some(first), Some(last)) = (points.first(), points.last()) else { return s };
    if s <= first.at as f64 {
        return (s - first.at as f64) / first.speed as f64;
    }
    let mut sum = 0.0;
    for w in points.windows(2) {
        let (a, b) = (w[0].at as f64, w[1].at as f64);
        let (va, slope) = (w[0].speed as f64, (w[1].speed - w[0].speed) as f64 / (b - a));
        let way = s.min(b) - a;
        sum += if slope.abs() < 1e-6 { way / va } else { (1.0 + slope * way / va).ln() / slope };
        if s <= b {
            return sum;
        }
    }
    sum + (s - last.at as f64) / last.speed as f64
}

/// Seconds it takes to play the file from `a` to `b`.
pub fn lasts(points: &[Pace], a: f32, b: f32) -> f32 {
    (taken(points, b as f64) - taken(points, a as f64)) as f32
}

/// Where in the file playing from `from` gets to after `seconds`, which may be negative.
pub fn reaches(points: &[Pace], from: f32, seconds: f32) -> f32 {
    let (Some(first), Some(last)) = (points.first(), points.last()) else { return from + seconds };
    let mut left = taken(points, from as f64) + seconds as f64;
    if left <= 0.0 {
        return (first.at as f64 + left * first.speed as f64) as f32;
    }
    for w in points.windows(2) {
        let (a, b) = (w[0].at as f64, w[1].at as f64);
        let (va, slope) = (w[0].speed as f64, (w[1].speed - w[0].speed) as f64 / (b - a));
        let whole = taken(&[w[0], w[1]], b);
        if left <= whole {
            let way = if slope.abs() < 1e-6 { left * va } else { va / slope * ((slope * left).exp() - 1.0) };
            return (a + way) as f32;
        }
        left -= whole;
    }
    (last.at as f64 + left * last.speed as f64) as f32
}
