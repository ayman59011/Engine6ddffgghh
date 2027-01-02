//! A mask of any shape, drawn point by point, which can change over time.
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Most points of a shape.
pub const MOST: usize = 200;

/// Shows only the part of a layer inside a shape. Points are fractions of the layer's width and height
/// from its top left corner, before any crop, and may lie outside it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct Outline {
    /// 3 to 200 points in order around the shape, as [x, y].
    pub points: Vec<[f32; 2]>,
    /// Runs through the points in curves instead of straight lines.
    pub smooth: bool,
    /// Soft edge in pixels.
    pub feather: f32,
    /// Shows what is outside instead.
    pub invert: bool,
    /// The shape at other moments, in order of time, each with as many points. Between two it changes evenly.
    /// `points` counts only when there are none.
    pub keys: Vec<OutlineKey>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct OutlineKey {
    /// Seconds on the project timeline.
    pub t: f32,
    pub points: Vec<[f32; 2]>,
}

impl Outline {
    pub fn check(&self) -> Result<(), String> {
        let count = self.points.len();
        if !(3..=MOST).contains(&count) || self.keys.iter().any(|k| k.points.len() != count) {
            return Err(format!("a shape has 3 to {MOST} points, as many at every moment"));
        }
        let mut all = self.points.iter().chain(self.keys.iter().flat_map(|k| &k.points)).flatten();
        if !all.all(|v| (-20.0..=20.0).contains(v)) || !(0.0..=500.0).contains(&self.feather) {
            return Err("points are fractions of the layer, and the soft edge 0 to 500 pixels".into());
        }
        if self.keys.len() > 20_000 || !self.keys.iter().all(|k| k.t.is_finite()) {
            return Err("the moments of a shape must be numbers".into());
        }
        if self.keys.windows(2).any(|w| w[1].t - w[0].t < 1e-3) {
            return Err("the moments of a shape must be in order and apart".into());
        }
        Ok(())
    }

    /// The points at a moment.
    pub fn at(&self, t: f32) -> Vec<[f32; 2]> {
        let next = self.keys.partition_point(|k| k.t <= t);
        match (next.checked_sub(1).and_then(|i| self.keys.get(i)), self.keys.get(next)) {
            (Some(a), Some(b)) => {
                let k = (t - a.t) / (b.t - a.t);
                let between = |(a, b): (&[f32; 2], &[f32; 2])| [a[0] + (b[0] - a[0]) * k, a[1] + (b[1] - a[1]) * k];
                a.points.iter().zip(&b.points).map(between).collect()
            }
            (Some(only), None) | (None, Some(only)) => only.points.clone(),
            (None, None) => self.points.clone(),
        }
    }

    /// Puts the points at a moment: on the shape itself, or as a moment of its own when it changes over time.
    /// A moment less than `near` seconds away is replaced.
    pub fn put(&mut self, t: f32, near: f32, points: Vec<[f32; 2]>) {
        if self.keys.is_empty() {
            self.points = points;
            return;
        }
        match self.keys.iter_mut().find(|k| (k.t - t).abs() < near) {
            Some(k) => k.points = points,
            None => self.put_key(t, points),
        }
    }

    /// Adds a moment, in place of one that is as good as there.
    pub fn put_key(&mut self, t: f32, points: Vec<[f32; 2]>) {
        self.keys.retain(|k| (k.t - t).abs() >= 2e-3);
        let i = self.keys.partition_point(|k| k.t < t);
        self.keys.insert(i, OutlineKey { t, points });
    }

    /// The same change to the points of every moment.
    pub fn each(&mut self, change: impl Fn(&mut Vec<[f32; 2]>)) {
        change(&mut self.points);
        self.keys.iter_mut().for_each(|k| change(&mut k.points));
    }
}

/// Places on the line for each point of a smooth shape.
pub const STEPS: usize = 12;

/// Corners of the closed line through the points: themselves, or many more along the curves.
pub fn line(points: &[[f32; 2]], smooth: bool) -> Vec<[f32; 2]> {
    let n = points.len();
    if !smooth || n < 3 {
        return points.to_vec();
    }
    let mut out = Vec::with_capacity(n * STEPS);
    for i in 0..n {
        let [a, b, c, d] = [n - 1, 0, 1, 2].map(|k| points[(i + k) % n]);
        for s in 0..STEPS {
            let t = s as f32 / STEPS as f32;
            out.push([0, 1].map(|k| {
                let (a, b, c, d) = (a[k], b[k], c[k], d[k]);
                let turn = (2.0 * a - 5.0 * b + 4.0 * c - d) * t * t + (3.0 * b - a - 3.0 * c + d) * t * t * t;
                b + 0.5 * ((c - a) * t + turn)
            }));
        }
    }
    out
}

/// The curve through the points from the first to the last, `STEPS` places for each piece.
pub fn open_line(points: &[[f32; 2]]) -> Vec<[f32; 2]> {
    let n = points.len();
    if n < 2 {
        return points.to_vec();
    }
    // A point beyond each end shapes it.
    let beyond = |a: [f32; 2], b: [f32; 2]| [a[0] * 2.0 - b[0], a[1] * 2.0 - b[1]];
    let mut all = vec![beyond(points[0], points[1])];
    all.extend(points);
    all.push(beyond(points[n - 1], points[n - 2]));
    line(&all, true)[STEPS..=n * STEPS].to_vec()
}

/// The points that matter of a line drawn by hand, closed or not: what is left out is nearer than `far` to the rest.
pub fn simplify(points: &[[f32; 2]], far: f32) -> Vec<[f32; 2]> {
    let (Some(first), Some(last)) = (points.first(), points.last()) else { return Vec::new() };
    if points.len() < 3 {
        return points.to_vec();
    }
    let wide = (last[0] - first[0]).hypot(last[1] - first[1]);
    let away = |p: &[f32; 2]| {
        let (x, y) = (p[0] - first[0], p[1] - first[1]);
        if wide < 1e-9 {
            return x.hypot(y);
        }
        // To the nearest place on the piece, not on the endless line.
        let along = ((x * (last[0] - first[0]) + y * (last[1] - first[1])) / (wide * wide)).clamp(0.0, 1.0);
        (x - along * (last[0] - first[0])).hypot(y - along * (last[1] - first[1]))
    };
    let furthest = (1..points.len() - 1).max_by(|a, b| away(&points[*a]).total_cmp(&away(&points[*b])));
    match furthest.filter(|i| away(&points[*i]) > far) {
        Some(i) => {
            let mut out = simplify(&points[..=i], far);
            out.pop();
            out.extend(simplify(&points[i..], far));
            out
        }
        None => vec![*first, *last],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shapes_change_evenly_between_moments() {
        let square = |by: f32| vec![[by, 0.0], [by + 1.0, 0.0], [by + 1.0, 1.0], [by, 1.0]];
        let mut o = Outline { points: square(0.0), ..Outline::default() };
        o.put(5.0, 0.1, square(3.0));
        assert_eq!((o.at(0.0), o.keys.len()), (square(3.0), 0), "a still shape just changes");
        o.keys = vec![OutlineKey { t: 1.0, points: square(0.0) }, OutlineKey { t: 3.0, points: square(2.0) }];
        o.check().unwrap();
        assert_eq!((o.at(0.0), o.at(2.0), o.at(9.0)), (square(0.0), square(1.0), square(2.0)));
        o.put(2.0, 0.1, square(5.0));
        o.put(3.05, 0.1, square(6.0));
        assert_eq!((o.keys.len(), o.at(2.0), o.at(9.0)), (3, square(5.0), square(6.0)));
        o.check().unwrap();
        o.keys[1].points.pop();
        assert!(o.check().is_err());
        assert!(Outline { points: vec![[0.0, 0.0]; 2], ..Outline::default() }.check().is_err());
    }

    #[test]
    fn a_line_drawn_by_hand_keeps_its_corners() {
        // Around a square, with a small tremble.
        let side = |a: [f32; 2], b: [f32; 2]| {
            (0..50).map(move |i| {
                let t = i as f32 / 50.0;
                [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t + (i % 2) as f32 * 0.002]
            })
        };
        let c = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
        let drawn: Vec<_> = (0..4).flat_map(|i| side(c[i], c[(i + 1) % 4])).collect();
        let few = simplify(&drawn, 0.02);
        assert!((4..=6).contains(&few.len()), "{few:?}");
        for corner in c {
            assert!(few.iter().any(|p| (p[0] - corner[0]).hypot(p[1] - corner[1]) < 0.05), "{few:?}");
        }
        // Curves go through the points.
        let round = line(&few, true);
        assert!(few.iter().all(|p| round.iter().any(|q| (p[0] - q[0]).hypot(p[1] - q[1]) < 1e-5)));
    }
}
