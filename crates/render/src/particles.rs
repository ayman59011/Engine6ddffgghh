//! Snow, rain, sparks and the like. Where each one is follows from the time alone, so any moment can be drawn
//! by itself and always looks the same.
use crate::style::scatter;
use rayon::prelude::*;
use std::f32::consts::TAU;
use studio_core::{parse_color, ParticleKind, Particles};
use tiny_skia::Pixmap;

/// Colours of confetti.
const PAPER: [[f32; 3]; 6] = [
    [255.0, 77.0, 109.0],
    [255.0, 210.0, 90.0],
    [77.0, 208.0, 225.0],
    [129.0, 199.0, 132.0],
    [186.0, 104.0, 200.0],
    [255.0, 138.0, 101.0],
];

enum Form {
    /// Soft from this part of the radius outwards.
    Dot {
        hard: f32,
    },
    /// A line from the centre, this far.
    Streak {
        x: f32,
        y: f32,
    },
    /// Half the width and height, and the turn.
    Paper {
        w: f32,
        h: f32,
        sin: f32,
        cos: f32,
    },
    Bubble,
}

struct Bit {
    x: f32,
    y: f32,
    /// Nothing is drawn further away than this, except along a streak.
    r: f32,
    color: [f32; 3],
    alpha: f32,
    form: Form,
}

impl Bit {
    /// Left, top, right and bottom.
    fn bounds(&self) -> [f32; 4] {
        let (x, y) = if let Form::Streak { x, y } = self.form { (x, y) } else { (0.0, 0.0) };
        let r = self.r + 1.0;
        [self.x + x.min(0.0) - r, self.y + y.min(0.0) - r, self.x + x.max(0.0) + r, self.y + y.max(0.0) + r]
    }

    /// How much of a pixel this far from the centre it covers.
    fn cover(&self, dx: f32, dy: f32) -> f32 {
        // One pixel of soft edge.
        let edge = |inside: f32| (inside + 0.5).clamp(0.0, 1.0);
        match self.form {
            Form::Dot { hard } => {
                let k = ((self.r - dx.hypot(dy)) / (self.r * (1.0 - hard)).max(1.0)).clamp(0.0, 1.0);
                k * k * (3.0 - 2.0 * k)
            }
            Form::Streak { x, y } => {
                let along = ((dx * x + dy * y) / (x * x + y * y).max(1e-6)).clamp(0.0, 1.0);
                // It fades towards its tail.
                edge(self.r - (dx - along * x).hypot(dy - along * y)) * (1.0 - along * 0.85)
            }
            Form::Paper { w, h, sin, cos } => {
                let (u, v) = (dx * cos + dy * sin, dy * cos - dx * sin);
                edge(w - u.abs()) * edge(h - v.abs())
            }
            Form::Bubble => {
                let d = dx.hypot(dy);
                let wall = (1.0 - (d - self.r * 0.92).abs() / (self.r * 0.09).max(0.8)).clamp(0.0, 1.0);
                let shine = (1.0 - (dx + self.r * 0.38).hypot(dy + self.r * 0.42) / (self.r * 0.2)).clamp(0.0, 1.0);
                (wall * 0.75 + shine + if d < self.r { 0.1 } else { 0.0 }).min(1.0)
            }
        }
    }
}

/// How many there are in a full-size picture at the largest amount.
fn most(kind: ParticleKind) -> f32 {
    match kind {
        ParticleKind::Snow => 900.0,
        ParticleKind::Rain => 1100.0,
        ParticleKind::Sparks => 700.0,
        ParticleKind::Confetti => 500.0,
        ParticleKind::Dust => 400.0,
        ParticleKind::Bubbles => 180.0,
        ParticleKind::Smoke => 160.0,
    }
}

/// Number `n` of them at second `t`, in a picture `w` by `h`.
fn bit(p: &Particles, n: u32, t: f32, (w, h): (f32, f32), color: [f32; 3]) -> Bit {
    // Sizes suit a picture 1080 pixels high.
    let unit = w.min(h) / 1080.0 * p.size;
    let any = |what: u32| scatter(n.wrapping_mul(16).wrapping_add(what), p.seed);
    let depth = any(0);
    // Each goes through the picture again and again, somewhere else each time.
    let (speed, reach) = match p.kind {
        ParticleKind::Snow => (0.07 + 0.11 * depth, 24.0),
        ParticleKind::Rain => (1.3 + 0.8 * depth, 90.0),
        ParticleKind::Sparks => (0.25 + 0.4 * depth, 20.0),
        ParticleKind::Confetti => (0.16 + 0.16 * depth, 24.0),
        ParticleKind::Dust => (0.05 + 0.06 * depth, 24.0),
        ParticleKind::Bubbles => (0.08 + 0.12 * depth, 50.0),
        ParticleKind::Smoke => (0.06 + 0.05 * depth, 300.0),
    };
    let way = any(1) + t * speed * p.speed;
    let (round, part) = (way.floor(), way - way.floor());
    let here =
        |what: u32| scatter(n.wrapping_mul(16).wrapping_add(what), p.seed ^ (round as i32 as u32).wrapping_mul(977));
    let sway = |rate: f32, far: f32| ((t * p.speed * rate * (0.6 + 0.8 * any(2)) + any(3)) * TAU).sin() * far * unit;
    let reach = reach * unit.max(0.05);
    let rises = matches!(p.kind, ParticleKind::Sparks | ParticleKind::Bubbles | ParticleKind::Smoke);
    let down = part * (h + 2.0 * reach) - reach;
    let y = if rises { h - down } else { down };
    // The wind carries it while it crosses. It starts from wider out, so that no corner stays empty.
    let drift = p.wind * (h + 2.0 * reach);
    let from = here(4) * (w + drift.abs() + 2.0 * reach) - reach - drift.max(0.0);
    let x = from + part * drift;
    let (r, alpha, form, x, color) = match p.kind {
        ParticleKind::Snow => {
            let r = (3.0 + 13.0 * depth * depth) * unit;
            (r, 0.45 + 0.5 * depth, Form::Dot { hard: 0.25 }, x + sway(0.35, 16.0), color)
        }
        ParticleKind::Rain => {
            let long = (28.0 + 46.0 * depth) * unit;
            let (sin, cos) = p.wind.atan().sin_cos();
            let back = Form::Streak { x: -sin * long, y: -cos * long };
            ((0.6 + 0.8 * depth) * unit, 0.25 + 0.4 * depth, back, x, color)
        }
        ParticleKind::Sparks => {
            let flicker = 0.65 + 0.35 * ((t * (6.0 + 9.0 * any(5)) + any(6)) * TAU).sin();
            let life = (1.0 - part / (0.55 + 0.45 * any(7))).clamp(0.0, 1.0);
            let r = (5.0 + 12.0 * depth * depth) * unit * (0.5 + 0.5 * life);
            // White-hot at first.
            let hot = color.map(|c| c + (255.0 - c) * life * 0.45);
            (r, (life * 2.5).min(1.0) * flicker, Form::Dot { hard: 0.4 }, x + sway(0.7, 26.0), hot)
        }
        ParticleKind::Confetti => {
            let (sin, cos) = ((t * p.speed * (0.2 + 0.5 * any(5)) + any(6)) * TAU).sin_cos();
            let flip = ((t * p.speed * (0.5 + any(7)) + any(8)) * TAU).cos();
            let w = (8.0 + 8.0 * depth) * unit;
            let h = w * 0.6 * flip.abs().max(0.08);
            let paper = PAPER[(any(9) * 5.99) as usize].map(|c| c * (0.72 + 0.28 * flip.abs()));
            (w * 1.3, 1.0, Form::Paper { w, h, sin, cos }, x + sway(0.3, 34.0), paper)
        }
        ParticleKind::Dust => {
            let glow = (((t * (0.12 + 0.25 * any(5)) + any(6)) * TAU).sin() * 0.5 + 0.5).powi(2);
            ((5.0 + 19.0 * depth * depth) * unit, glow * 0.85, Form::Dot { hard: 0.05 }, x + sway(0.15, 40.0), color)
        }
        ParticleKind::Bubbles => {
            ((7.0 + 30.0 * depth * depth) * unit, 0.5 + 0.4 * any(5), Form::Bubble, x + sway(0.25, 20.0), color)
        }
        ParticleKind::Smoke => {
            let r = (70.0 + 210.0 * part) * (0.7 + 0.6 * any(5)) * unit;
            let alpha = (part * 6.0).min(1.0) * (1.0 - part).powf(1.2) * 0.3;
            (r, alpha, Form::Dot { hard: 0.0 }, x + sway(0.08, 60.0), color)
        }
    };
    Bit { x, y, r: r.max(0.3), color, alpha, form }
}

/// The picture at second `t`, `density` times its size.
pub fn draw(p: &Particles, t: f32, density: f32) -> Option<Pixmap> {
    let side = |v: f32| ((v * density).round() as u32).max(1);
    let mut pix = Pixmap::new(side(p.width), side(p.height))?;
    let size = (pix.width() as f32, pix.height() as f32);
    let [r, g, b, a] = parse_color(&p.color).unwrap_or([255; 4]);
    let color = [r, g, b].map(f32::from);
    // As many in every part of a large or small picture; they shrink with its shorter side.
    let (w, h) = (p.width, p.height);
    let many = most(p.kind) * p.amount * (w.max(h) / w.min(h) / (16.0 / 9.0)).clamp(0.5, 4.0);
    let bits: Vec<Bit> = (0..many.round() as u32).map(|n| bit(p, n, t, size, color)).collect();
    let wide = pix.width() as usize;
    const ROWS: usize = 24;
    pix.data_mut().par_chunks_mut(wide * 4 * ROWS).enumerate().for_each(|(band, data)| {
        let top = band * ROWS;
        let end = top + data.len() / (wide * 4);
        for bit in &bits {
            let [x0, y0, x1, y1] = bit.bounds();
            let clip = |v: f32, lo: usize, hi: usize| (v.max(0.0) as usize).clamp(lo, hi);
            let (x0, x1) = (clip(x0, 0, wide), clip(x1.ceil(), 0, wide));
            for y in clip(y0, top, end)..clip(y1.ceil(), top, end) {
                for x in x0..x1 {
                    let k = bit.cover(x as f32 + 0.5 - bit.x, y as f32 + 0.5 - bit.y);
                    let k = k * bit.alpha * a as f32 / 255.0;
                    if k <= 0.002 {
                        continue;
                    }
                    let px = &mut data[((y - top) * wide + x) * 4..][..4];
                    for (c, color) in px.iter_mut().zip(bit.color.into_iter().chain([255.0])) {
                        *c = (*c as f32 * (1.0 - k) + color * k).round() as u8;
                    }
                }
            }
        }
    });
    // Rounding each time can leave a colour a step above the opacity, which a picture may not have.
    pix.data_mut().par_chunks_mut(wide * 4).for_each(|row| {
        for px in row.chunks_mut(4) {
            let a = px[3];
            px[..3].iter_mut().for_each(|c| *c = (*c).min(a));
        }
    });
    Some(pix)
}
