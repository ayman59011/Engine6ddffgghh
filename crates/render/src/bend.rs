//! Text along a line that bends. The picture of the straight text is bent as a whole, in strips, so that joined
//! letters such as the Arabic ones stay joined.
use studio_core::{outline, Align, PathShape, TextPath};
use tiny_skia::{Pixmap, PremultipliedColorU8};

/// Largest side of the result.
const MOST: f32 = 12_000.0;

/// The straight text: its picture, how many of its pixels make one of the result, the empty edge at its left
/// and right, and where its line is, in its own pixels.
pub struct Straight<'a> {
    pub picture: &'a Pixmap,
    pub fine: f32,
    pub edge: f32,
    pub line: f32,
}

type V = [f64; 2];

fn add(a: V, b: V, k: f64) -> V {
    [a[0] + b[0] * k, a[1] + b[1] * k]
}
fn dot(a: V, b: V) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}
fn cross(a: V, b: V) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}

/// The line to follow, as many points that lie equally far apart, with the direction at each.
struct Route {
    points: Vec<V>,
    along: Vec<V>,
    step: f64,
    closed: bool,
}

impl Route {
    fn new(line: Vec<V>, closed: bool, round: f64) -> Option<Self> {
        let far = |w: &[V]| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]);
        let length: f64 = line.windows(2).map(far).sum();
        if !(length > 1.0) || !length.is_finite() {
            return None;
        }
        let parts = (length / 2.0).ceil().clamp(8.0, 20_000.0) as usize;
        let step = length / parts as f64;
        let mut points = Vec::with_capacity(parts + 1);
        let (mut passed, mut next) = (0.0, 0.0);
        for w in line.windows(2) {
            let piece = far(w);
            while next <= passed + piece && points.len() < parts {
                let k = if piece > 0.0 { (next - passed) / piece } else { 0.0 };
                points.push([w[0][0] + (w[1][0] - w[0][0]) * k, w[0][1] + (w[1][1] - w[0][1]) * k]);
                next += step;
            }
            passed += piece;
        }
        points.extend(line.last());
        // The direction over a short way, so that a corner drawn by hand does not break a letter.
        let n = points.len() as i64;
        let reach = ((round / step).round() as i64).clamp(1, n / 4 + 1);
        let at = |i: i64| -> V {
            if closed {
                points[i.rem_euclid(n - 1) as usize]
            } else {
                points[i.clamp(0, n - 1) as usize]
            }
        };
        let along = (0..n).map(|i| {
            let (a, b) = (at(i - reach), at(i + reach));
            let (x, y) = (b[0] - a[0], b[1] - a[1]);
            let size = x.hypot(y).max(1e-9);
            [x / size, y / size]
        });
        let along = along.collect();
        Some(Self { points, along, step, closed })
    }

    fn length(&self) -> f64 {
        self.step * (self.points.len() - 1) as f64
    }

    /// The place `s` pixels along it and the direction there. Beyond its ends it goes straight on.
    fn at(&self, s: f64) -> (V, V) {
        let length = self.length();
        let inside = if self.closed { s.rem_euclid(length) } else { s.clamp(0.0, length) };
        let f = inside / self.step;
        let i = (f as usize).min(self.points.len() - 2);
        let k = f - i as f64;
        let between = |v: &[V]| [0, 1].map(|c| v[i][c] + (v[i + 1][c] - v[i][c]) * k);
        let along = between(&self.along);
        let size = along[0].hypot(along[1]).max(1e-9);
        let along = along.map(|v| v / size);
        let beyond = if self.closed { 0.0 } else { s - inside };
        (add(between(&self.points), along, beyond), along)
    }
}

/// The line for a text `width` pixels wide with letters `tall` pixels high, from left to right.
fn route(path: &TextPath, width: f64, tall: f64) -> Option<Route> {
    let steps = |n: usize, f: &dyn Fn(f64) -> V| (0..=n).map(|i| f(i as f64 / n as f64)).collect::<Vec<V>>();
    let up = if path.flip { -1.0 } else { 1.0 };
    let (line, closed) = match path.shape {
        PathShape::Arc => {
            let bend = (path.bend as f64).to_radians() * up;
            if bend.abs() < 0.01 {
                (vec![[-width / 2.0, 0.0], [width / 2.0, 0.0]], false)
            } else {
                let r = width / bend;
                (steps(360, &|k| [r * ((k - 0.5) * bend).sin(), r - r * ((k - 0.5) * bend).cos()]), false)
            }
        }
        PathShape::Circle => {
            let r = path.size as f64 / 2.0;
            let turn = std::f64::consts::TAU;
            // Over the top with the clock, or inside along the bottom the other way.
            (steps(720, &|k| [r * (k * turn).sin(), -up * r * (k * turn).cos()]), true)
        }
        PathShape::Wave => {
            let turn = std::f64::consts::TAU * path.waves as f64;
            (steps(1200, &|k| [width * (k - 0.5), -up * path.size as f64 / 2.0 * (k * turn).sin()]), false)
        }
        PathShape::Drawn => {
            let mut line: Vec<V> = outline::open_line(&path.points).iter().map(|v| v.map(f64::from)).collect();
            if line.len() < 2 {
                return None;
            }
            // Letters stand upright whichever way it was drawn.
            if (line[line.len() - 1][0] < line[0][0]) != path.flip {
                line.reverse();
            }
            (line, false)
        }
    };
    Route::new(line, closed, tall * 0.3)
}

/// Bends the text. `along` moves it on, 1 by the whole length of the line. The middle of the result is the middle
/// of a circle or what the drawn points count from, and else the middle of the text.
pub fn bend(text: &Straight, path: &TextPath, align: Align, size: f32, along: f32) -> Option<Pixmap> {
    let (pw, ph) = (text.picture.width() as i64, text.picture.height() as i64);
    let fine = text.fine as f64;
    let edge = text.edge as f64 / fine;
    let width = (pw as f64 / fine - 2.0 * edge).max(1.0);
    let route = route(path, width, size as f64)?;
    let room = route.length() - width;
    let first = match (align, route.closed) {
        (Align::Left, _) => 0.0,
        (Align::Center, true) => -width / 2.0,
        (Align::Right, true) => -width,
        (Align::Center, false) => room / 2.0,
        (Align::Right, false) => room,
    };
    let (above, below) = (text.line as f64 / fine, (ph as f64 - text.line as f64) / fine);
    let count = ((width + 2.0 * edge) / (size as f64 / 10.0).clamp(2.0, 8.0)).ceil().clamp(1.0, 4000.0) as usize;
    let wide = (width + 2.0 * edge) / count as f64;
    // Across the line, each strip begins here with this direction up.
    let strips = |more: f64| -> Vec<(V, V)> {
        let from = first - edge + more * route.length();
        let all = (0..=count).map(|i| route.at(from + i as f64 * wide));
        all.map(|(p, t)| (p, [t[1], -t[0]])).collect()
    };
    let around = |all: &[(V, V)]| {
        let ends = all.iter().flat_map(|(p, n)| [add(*p, *n, above), add(*p, *n, -below)]);
        ends.fold([f64::MAX, f64::MAX, f64::MIN, f64::MIN], |b, p| {
            [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])]
        })
    };
    let middle = match path.shape {
        PathShape::Circle | PathShape::Drawn => [0.0, 0.0],
        _ => {
            let b = around(&strips(0.0));
            [(b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0]
        }
    };
    let strips = strips(along as f64);
    let b = around(&strips);
    let half = |i: usize| ((b[i] - middle[i]).abs().max((b[i + 2] - middle[i]).abs()) + 1.0).ceil();
    let (hw, hh) = (half(0), half(1));
    if hw.max(hh) * 2.0 > MOST as f64 {
        return None;
    }
    let mut out = Pixmap::new(hw as u32 * 2, hh as u32 * 2)?;
    let (w, h) = (out.width() as i64, out.height() as i64);
    let pixels = out.pixels_mut();
    let letters = text.picture.pixels();
    let sample = |x: f64, y: f64| -> [f64; 4] {
        let (x, y) = (x - 0.5, y - 0.5);
        let (i, j) = (x.floor(), y.floor());
        let (fx, fy) = (x - i, y - j);
        let mut sum = [0.0; 4];
        for (dx, dy, k) in
            [(0, 0, (1.0 - fx) * (1.0 - fy)), (1, 0, fx * (1.0 - fy)), (0, 1, (1.0 - fx) * fy), (1, 1, fx * fy)]
        {
            let (i, j) = (i as i64 + dx, j as i64 + dy);
            if i >= 0 && j >= 0 && i < pw && j < ph && k > 0.0 {
                let c = letters[(j * pw + i) as usize];
                [c.red(), c.green(), c.blue(), c.alpha()].iter().zip(&mut sum).for_each(|(c, s)| *s += *c as f64 * k);
            }
        }
        sum
    };
    for (i, pair) in strips.windows(2).enumerate() {
        let ((p0, n0), (p1, n1)) = (pair[0], pair[1]);
        let (e, m) = (add(p1, p0, -1.0), add(n1, n0, -1.0));
        let b = around(pair);
        let low = |v: f64, half: f64, c: usize| (v - middle[c] + half).floor().max(0.0) as i64;
        let high = |v: f64, half: f64, c: usize, most: i64| ((v - middle[c] + half).ceil() as i64).min(most - 1);
        for y in low(b[1], hh, 1)..=high(b[3], hh, 1, h) {
            for x in low(b[0], hw, 0)..=high(b[2], hw, 0, w) {
                let at = [x as f64 + 0.5 - hw + middle[0], y as f64 + 0.5 - hh + middle[1]];
                let q = add(at, p0, -1.0);
                // How far across the strip, 0 to 1: where the direction up meets this pixel.
                let (c, b, a) = (cross(q, n0), cross(q, m) - cross(e, n0), -cross(e, m));
                let roots = if a.abs() < 1e-9 {
                    [-c / b, f64::NAN]
                } else {
                    let d = b * b - 4.0 * a * c;
                    if d < 0.0 {
                        continue;
                    }
                    let k = -0.5 * (b + d.sqrt().copysign(b));
                    [k / a, c / k]
                };
                for u in roots {
                    if !(0.0..1.0).contains(&u) {
                        continue;
                    }
                    let n = add(n0, m, u);
                    let up = dot(add(q, e, -u), n) / dot(n, n);
                    // Inside a bend that is narrower than the letters are high, they would fold over.
                    if up > above || up < -below || dot(add(e, m, up), e) <= 0.0 {
                        continue;
                    }
                    let c = sample((i as f64 + u) * wide * fine, text.line as f64 - up * fine);
                    if c[3] < 0.5 {
                        continue;
                    }
                    let to = &mut pixels[(y * w + x) as usize];
                    let left = 1.0 - c[3] / 255.0;
                    let mix = |s: f64, d: u8| (s + d as f64 * left).round().clamp(0.0, 255.0) as u8;
                    let alpha = mix(c[3], to.alpha());
                    let [r, g, b] =
                        [(c[0], to.red()), (c[1], to.green()), (c[2], to.blue())].map(|(s, d)| mix(s, d).min(alpha));
                    *to = PremultipliedColorU8::from_rgba(r, g, b, alpha).unwrap_or(*to);
                }
            }
        }
    }
    Some(out)
}
