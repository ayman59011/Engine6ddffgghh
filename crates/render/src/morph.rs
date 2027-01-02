//! Shapes on the way to being other shapes.
use crate::shapes;
use studio_core::morph::{Between, Figure, Form};
use studio_core::{outline, parse_color, ShapeKind};
use tiny_skia::*;

type V = [f32; 2];

/// Its outline in its own box, which starts at 0, 0.
fn path(f: &Figure) -> Option<Path> {
    let [w, h] = f.size;
    match &f.form {
        Form::Rect { radius } => shapes::rounded(w, h, *radius),
        Form::Ellipse => shapes::ellipse(w, h),
        Form::Shape { kind } => shapes::path(*kind, w, h),
        Form::Drawn { points } => {
            closed(&outline::line(points, true).iter().map(|p| [p[0] * w, p[1] * h]).collect::<Vec<_>>())
        }
    }
}

fn closed(line: &[V]) -> Option<Path> {
    let mut b = PathBuilder::new();
    for (i, p) in line.iter().enumerate() {
        if i == 0 {
            b.move_to(p[0], p[1]);
        } else {
            b.line_to(p[0], p[1]);
        }
    }
    b.close();
    b.finish()
}

fn apart(a: V, b: V) -> f32 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

/// The corners of its outline around its middle, with the clock.
fn line(f: &Figure) -> Option<Vec<V>> {
    let [w, h] = f.size;
    let path = if let Form::Shape { kind: ShapeKind::Bubble } = f.form { bubble(w, h)? } else { path(f)? };
    let mut out: Vec<V> = Vec::new();
    let mut last = Point::zero();
    let mut add = |p: Point| {
        let p = [p.x - w / 2.0, p.y - h / 2.0];
        if out.last().is_none_or(|q| apart(*q, p) > 0.01) {
            out.push(p);
        }
    };
    const PARTS: usize = 24;
    for s in path.segments() {
        match s {
            PathSegment::MoveTo(p) | PathSegment::LineTo(p) => {
                add(p);
                last = p;
            }
            PathSegment::QuadTo(a, p) => {
                for i in 1..=PARTS {
                    let (t, l) = (i as f32 / PARTS as f32, last);
                    let u = 1.0 - t;
                    let at = |l: f32, a: f32, p: f32| u * u * l + 2.0 * u * t * a + t * t * p;
                    add(Point::from_xy(at(l.x, a.x, p.x), at(l.y, a.y, p.y)));
                }
                last = p;
            }
            PathSegment::CubicTo(a, b, p) => {
                for i in 1..=PARTS {
                    let (t, l) = (i as f32 / PARTS as f32, last);
                    let u = 1.0 - t;
                    let at = |l: f32, a: f32, b: f32, p: f32| {
                        u * u * u * l + 3.0 * u * u * t * a + 3.0 * u * t * t * b + t * t * t * p
                    };
                    add(Point::from_xy(at(l.x, a.x, b.x, p.x), at(l.y, a.y, b.y, p.y)));
                }
                last = p;
            }
            PathSegment::Close => {}
        }
    }
    while out.len() > 1 && apart(out[0], out[out.len() - 1]) <= 0.01 {
        out.pop();
    }
    let n = out.len();
    let area: f32 = (0..n).map(|i| out[i][0] * out[(i + 1) % n][1] - out[(i + 1) % n][0] * out[i][1]).sum();
    if area < 0.0 {
        out.reverse();
    }
    (n > 2).then_some(out)
}

/// The speech bubble in one line.
fn bubble(w: f32, h: f32) -> Option<Path> {
    let body = h * 0.8;
    let r = (w.min(body) * 0.28).min(w / 2.0);
    let k = r * 0.4477;
    let mut b = PathBuilder::new();
    b.move_to(r, 0.0);
    b.line_to(w - r, 0.0);
    b.cubic_to(w - k, 0.0, w, k, w, r);
    b.line_to(w, body - r);
    b.cubic_to(w, body - k, w - k, body, w - r, body);
    b.line_to((w * 0.45 - h * 0.018).clamp(r.min(w * 0.4), w - r), body);
    b.line_to(w * 0.2, h);
    b.line_to((w * 0.22).max(r).min(w * 0.4), body);
    b.line_to(r, body);
    b.cubic_to(k, body, 0.0, body - k, 0.0, body - r);
    b.line_to(0.0, r);
    b.cubic_to(0.0, k, k, 0.0, r, 0.0);
    b.close();
    b.finish()
}

/// A closed line and how far along it, 0 to 1, each corner is.
struct Loop {
    points: Vec<V>,
    at: Vec<f32>,
}

impl Loop {
    fn new(points: Vec<V>) -> Option<Self> {
        let n = points.len();
        let mut at = vec![0.0];
        for i in 0..n {
            at.push(at[i] + apart(points[i], points[(i + 1) % n]));
        }
        let length = at[n];
        at.iter_mut().for_each(|v| *v /= length);
        (length > 0.0).then_some(Self { points, at })
    }

    fn place(&self, s: f32) -> V {
        let s = s.rem_euclid(1.0);
        let n = self.points.len();
        let i = (self.at.partition_point(|v| *v <= s).max(1) - 1).min(n - 1);
        let k = (s - self.at[i]) / (self.at[i + 1] - self.at[i]).max(1e-9);
        let (a, b) = (self.points[i], self.points[(i + 1) % n]);
        [a[0] + (b[0] - a[0]) * k, a[1] + (b[1] - a[1]) * k]
    }

    /// Places evenly along it, as if it filled a box of 1 by 1.
    fn even(&self, n: usize, [w, h]: V) -> Vec<V> {
        (0..n).map(|i| self.place(i as f32 / n as f32)).map(|p| [p[0] / w, p[1] / h]).collect()
    }
}

fn draw(line: &[V], [w, h]: V, color: [u8; 4]) -> Option<Pixmap> {
    let path = closed(&line.iter().map(|p| [p[0] + w / 2.0, p[1] + h / 2.0]).collect::<Vec<_>>())?;
    let [r, g, b, a] = color;
    shapes::fill(w, h, &format!("#{r:02x}{g:02x}{b:02x}{a:02x}"), path)
}

pub fn between(m: &Between) -> Option<Pixmap> {
    // Exactly the shape it was or is.
    for (way, f) in [(0.0, &m.from), (1.0, &m.to)] {
        if m.way == way {
            return shapes::fill(f.size[0], f.size[1], &f.color, path(f)?);
        }
    }
    let (a, b) = (Loop::new(line(&m.from)?)?, Loop::new(line(&m.to)?)?);
    // The second starts where its places are nearest to those of the first, so that it does not turn over.
    const PLACES: usize = 120;
    let (from, to) = (a.even(PLACES, m.from.size), b.even(PLACES, m.to.size));
    let far = |by: &usize| {
        let sum = |i: usize| apart(from[i], to[(i + by) % PLACES]).powi(2);
        (0..PLACES).map(sum).sum::<f32>()
    };
    let by = (0..PLACES).min_by(|x, y| far(x).total_cmp(&far(y)))? as f32 / PLACES as f32;
    // A place for every corner of either, so that none is cut off.
    let mut places: Vec<f32> = a.at[..a.points.len()].to_vec();
    places.extend(b.at[..b.points.len()].iter().map(|s| (s - by).rem_euclid(1.0)));
    places.sort_by(f32::total_cmp);
    let mix = |x: f32, y: f32| x + (y - x) * m.way;
    let now = places.iter().map(|s| (a.place(*s), b.place(s + by)));
    let now: Vec<V> = now.map(|(p, q)| [mix(p[0], q[0]), mix(p[1], q[1])]).collect();
    // An ease that swings beyond the end makes it larger than either. Whole pixels keep its middle still.
    let size = [0, 1].map(|i| {
        let reach = now.iter().map(|p| p[i].abs() * 2.0).fold(0.0, f32::max);
        mix(m.from.size[i], m.to.size[i]).max(reach).ceil().clamp(1.0, 16_384.0)
    });
    let (c, d) = (parse_color(&m.from.color)?, parse_color(&m.to.color)?);
    let color = std::array::from_fn(|i| mix(c[i] as f32, d[i] as f32).round().clamp(0.0, 255.0) as u8);
    draw(&now, size, color)
}
