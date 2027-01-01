use crate::gpu;
use crate::lut::Lut;
use rayon::prelude::*;
use std::rc::Rc;
use studio_core::{curve, parse_color, Effect};
use tiny_skia::{Pixmap, PixmapPaint, Transform};

pub const MAX_BLUR: f32 = 200.0;

/// `density` turns sizes in layer pixels into picture pixels. `seed` moves the film grain.
/// `luts` are the colour tables of the `Lut` effects, in their order.
pub fn apply(mut pix: Pixmap, effects: &[Effect], luts: &[Rc<Lut>], density: f32, seed: u64) -> Pixmap {
    let mut luts = luts.iter();
    let mut rest = effects;
    while let Some(e) = rest.first() {
        // What the card knows goes to it in one piece, when that is worth the way there and back.
        let many = rest.iter().take_while(|e| gpu::knows(e)).count();
        let heavy = |e: &Effect| matches!(e, Effect::Blur { .. } | Effect::Glow { .. });
        if pix.width() * pix.height() > 200_000 && (many > 1 || (many == 1 && heavy(e))) {
            let mut own = luts.clone().cloned();
            if let Some(done) = gpu::card().and_then(|g| g.effects(&pix, &rest[..many], &mut own, density)) {
                let used = rest[..many].iter().filter(|e| matches!(e, Effect::Lut { .. })).count();
                luts = luts.as_slice()[used.min(luts.len())..].iter();
                (pix, rest) = (done, &rest[many..]);
                continue;
            }
        }
        rest = &rest[1..];
        match e {
            Effect::Blur { radius } => pix = blur(pix, radius.clamp(0.0, MAX_BLUR) * density),
            Effect::Pixelate { size } => pixelate(&mut pix, (size * density).clamp(1.0, 500.0) as usize),
            Effect::Sharpen { amount } => sharpen(&mut pix, amount.clamp(0.0, 1.0)),
            Effect::Glow { radius, amount } => {
                pix = glow(pix, radius.clamp(0.0, MAX_BLUR) * density, amount.clamp(0.0, 2.0))
            }
            Effect::RgbSplit { amount } => split(&mut pix, (amount.clamp(-200.0, 200.0) * density).round() as isize),
            Effect::Grain { amount } => grain(&mut pix, amount.clamp(0.0, 1.0), seed),
            Effect::Lut { amount, .. } => {
                if let Some(lut) = luts.next() {
                    lut.apply(&mut pix, *amount);
                }
            }
            Effect::Curves { all, red, green, blue } => {
                curves(&mut pix, &[red, green, blue].map(|own| table(all, own)));
            }
            _ => colour(&mut pix, e),
        }
    }
    pix
}

/// What a curve after the one for all colours makes of each step.
pub fn table(all: &[[f32; 2]], own: &[[f32; 2]]) -> [f32; 256] {
    std::array::from_fn(|i| curve::at(own, curve::at(all, i as f32 / 255.0)).clamp(0.0, 1.0))
}

/// Looks up each colour in its own table.
fn curves(pix: &mut Pixmap, tables: &[[f32; 256]; 3]) {
    each(pix, |_, px| {
        let alpha = px[3] as f32;
        if alpha == 0.0 {
            return;
        }
        for (c, table) in px.iter_mut().zip(tables) {
            // See-through pixels hold fractions of a step, so the place is between two entries.
            let at = (*c as f32 * 255.0 / alpha).min(255.0);
            let i = (at as usize).min(254);
            let v = table[i] + (table[i + 1] - table[i]) * (at - i as f32);
            *c = nearest(v * alpha);
        }
    });
}

/// Changes the colour of each pixel, working on unmultiplied values.
fn colour(pix: &mut Pixmap, effect: &Effect) {
    let target = match effect {
        Effect::Tint { color, .. } | Effect::ChromaKey { color, .. } => {
            parse_color(color).unwrap_or([0; 4]).map(|c| c as f32 / 255.0)
        }
        _ => [0.0; 4],
    };
    let (w, h) = (pix.width() as usize, pix.height() as f32);
    each(pix, |i, px| {
        let mut alpha = px[3] as f32 / 255.0;
        if alpha == 0.0 {
            return;
        }
        let mut c = [0, 1, 2].map(|i| px[i] as f32 / 255.0 / alpha);
        match effect {
            Effect::Brightness { amount } => c = c.map(|v| v + amount),
            Effect::Contrast { amount } => c = c.map(|v| (v - 0.5) * (1.0 + amount) + 0.5),
            Effect::Saturation { amount } => {
                let grey = 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
                c = c.map(|v| grey + (v - grey) * (1.0 + amount));
            }
            Effect::Invert => c = c.map(|v| 1.0 - v),
            Effect::Tint { amount, .. } => {
                let k = amount.clamp(0.0, 1.0);
                c = [0, 1, 2].map(|i| c[i] + (target[i] - c[i]) * k);
            }
            Effect::ChromaKey { tolerance, .. } => {
                let d = [0, 1, 2].iter().map(|&i| (c[i] - target[i]).powi(2)).sum::<f32>().sqrt() / 3f32.sqrt();
                // A short ramp past the tolerance keeps edges smooth.
                alpha *= ((d - tolerance) / 0.08).clamp(0.0, 1.0);
            }
            Effect::Sepia { amount } => {
                let grey = 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
                let brown = [grey * 1.2, grey, grey * 0.8];
                let k = amount.clamp(0.0, 1.0);
                c = [0, 1, 2].map(|i| c[i] + (brown[i] - c[i]) * k);
            }
            Effect::Hue { degrees } => {
                // Rotation about the grey axis.
                let (sin, cos) = degrees.to_radians().sin_cos();
                let mean = (c[0] + c[1] + c[2]) / 3.0;
                let turn = sin / 3f32.sqrt();
                c = [0, 1, 2].map(|i| {
                    let (next, last) = (c[(i + 1) % 3], c[(i + 2) % 3]);
                    mean + (c[i] - mean) * cos + (last - next) * turn
                });
            }
            Effect::Temperature { amount } => {
                c[0] += amount * 0.2;
                c[2] -= amount * 0.2;
            }
            Effect::Vignette { amount } => {
                let (x, y) = ((i % w) as f32 / w as f32 - 0.5, (i / w) as f32 / h - 0.5);
                let edge = ((x * x + y * y) * 2.0).clamp(0.0, 1.0);
                c = c.map(|v| v * (1.0 - amount.clamp(0.0, 1.0) * edge));
            }
            Effect::Levels { shadows, midtones, highlights } => {
                c = c.map(|v| {
                    let v = v.clamp(0.0, 1.0);
                    // Each weight is strongest in its own range of brightness.
                    let low = (1.0 - v).powi(3) * v.sqrt();
                    let (middle, high) = (v * (1.0 - v) * 4.0, v.powi(3));
                    v + low * shadows * 0.8 + middle * midtones * 0.35 + high * highlights * 0.5
                });
            }
            _ => {}
        }
        for i in 0..3 {
            px[i] = nearest(c[i].clamp(0.0, 1.0) * alpha * 255.0);
        }
        px[3] = nearest(alpha * 255.0);
    });
}

/// Gives every pixel with its number to `f`, on all processor cores.
fn each(pix: &mut Pixmap, f: impl Fn(usize, &mut [u8; 4]) + Sync) {
    const MANY: usize = 4096;
    pix.data_mut().par_chunks_mut(MANY * 4).enumerate().for_each(|(n, part)| {
        part.as_chunks_mut::<4>().0.iter_mut().enumerate().for_each(|(i, px)| f(n * MANY + i, px));
    });
}

/// Rounds a number that is not negative, much faster than `round`.
fn nearest(v: f32) -> u8 {
    (v + 0.5) as u8
}

/// Adds the difference between each pixel and its neighbours.
fn sharpen(pix: &mut Pixmap, amount: f32) {
    let (w, h) = (pix.width() as usize, pix.height() as usize);
    let source = pix.data().to_vec();
    pix.data_mut().par_chunks_exact_mut(w * 4).enumerate().for_each(|(y, row)| {
        for x in 0..w {
            let i = (y * w + x) * 4;
            let near = [
                (y * w + x.saturating_sub(1)) * 4,
                (y * w + (x + 1).min(w - 1)) * 4,
                (y.saturating_sub(1) * w + x) * 4,
                ((y + 1).min(h - 1) * w + x) * 4,
            ];
            for c in 0..3 {
                let around = near.iter().map(|n| source[n + c] as f32).sum::<f32>() / 4.0;
                let v = source[i + c] as f32;
                row[x * 4 + c] = (v + (v - around) * amount * 3.0).clamp(0.0, source[i + 3] as f32) as u8;
            }
        }
    });
}

/// Blurs the bright parts and adds them back as light.
fn glow(pix: Pixmap, radius: f32, amount: f32) -> Pixmap {
    let mut light = pix.clone();
    each(&mut light, |_, px| {
        let grey = px[..3].iter().map(|c| *c as f32).sum::<f32>() / 765.0;
        let k = ((grey - 0.35) / 0.4).clamp(0.0, 1.0);
        px.iter_mut().for_each(|c| *c = (*c as f32 * k) as u8);
    });
    let light = blur(light, radius);
    let Some(mut out) = Pixmap::new(light.width(), light.height()) else { return pix };
    let inset = ((light.width() - pix.width()) / 2) as i32;
    out.draw_pixmap(inset, inset, pix.as_ref(), &PixmapPaint::default(), Transform::identity(), None);
    let light = light.data().as_chunks::<4>().0;
    each(&mut out, |i, px| {
        for (c, l) in px.iter_mut().zip(light[i]) {
            let (a, b) = (*c as f32, l as f32 * amount);
            *c = nearest(a + b.min(255.0) * (1.0 - a / 255.0));
        }
        let alpha = px[3];
        px[..3].iter_mut().for_each(|c| *c = (*c).min(alpha));
    });
    out
}

/// Takes red from one side and blue from the other.
fn split(pix: &mut Pixmap, by: isize) {
    let w = pix.width() as usize;
    let source = pix.data().to_vec();
    pix.data_mut().par_chunks_exact_mut(w * 4).enumerate().for_each(|(y, row)| {
        let at = |x: isize| (y * w + x.clamp(0, w as isize - 1) as usize) * 4;
        for x in 0..w {
            let (left, right) = (at(x as isize - by), at(x as isize + by));
            let px = &mut row[x * 4..x * 4 + 4];
            (px[0], px[2]) = (source[left], source[right + 2]);
            px[3] = px[3].max(px[0]).max(px[2]);
        }
    });
}

fn grain(pix: &mut Pixmap, amount: f32, seed: u64) {
    let w = pix.width() as usize;
    pix.data_mut().par_chunks_exact_mut(w * 4).enumerate().for_each(|(y, row)| {
        // A small random generator for each row, the same in every render of the frame.
        let mut state =
            (seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (y as u64 + 1).wrapping_mul(0xD1B5_4A32_D192_ED03)) | 1;
        for px in row.chunks_exact_mut(4) {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            let noise = ((state >> 40) as f32 / (1u64 << 24) as f32 - 0.5) * amount * 0.5 * px[3] as f32;
            for c in 0..3 {
                px[c] = (px[c] as f32 + noise).clamp(0.0, px[3] as f32) as u8;
            }
        }
    });
}

/// Each block takes the colour of its middle pixel.
fn pixelate(pix: &mut Pixmap, block: usize) {
    let (w, h) = (pix.width() as usize, pix.height() as usize);
    let source = pix.data().to_vec();
    each(pix, |i, px| {
        let middle = |v: usize, max: usize| (v / block * block + block / 2).min(max - 1);
        let at = (middle(i / w, h) * w + middle(i % w, w)) * 4;
        px.copy_from_slice(&source[at..at + 4]);
    });
}

/// Keeps the people that `mask` shows in white. What is behind them goes, or is blurred.
pub fn cut_out(pix: &mut Pixmap, mask: &Pixmap, blurred: f32, edge: f32) {
    let behind = (blurred >= 2.0).then(|| blur(pix.clone(), blurred));
    let pad = behind.as_ref().map_or(0, |b| (b.width() - pix.width()) as usize / 2);
    let row = pix.width() as usize * 4;
    let edge = edge.clamp(-1.0, 1.0) * 0.8;
    let share: Vec<u32> = (0..256)
        .map(|v| {
            let v = v as f32 / 255.0;
            let v = if edge < 0.0 { (v + edge) / (1.0 + edge) } else { v / (1.0 - edge) };
            (v.clamp(0.0, 1.0) * 255.0).round() as u32
        })
        .collect();
    pix.data_mut().par_chunks_mut(row).zip(mask.data().par_chunks(row)).enumerate().for_each(|(y, (line, mask))| {
        for (x, (px, m)) in line.as_chunks_mut::<4>().0.iter_mut().zip(mask.as_chunks::<4>().0).enumerate() {
            let m = share[m[0] as usize];
            let back = behind.as_ref().map_or([0; 4], |b| {
                let at = ((y + pad) * b.width() as usize + x + pad) * 4;
                let b = &b.data()[at..at + 4];
                // At the sides the blur mixed in emptiness; this takes it out again.
                let (full, have) = (px[3] as u32, b[3].max(1) as u32);
                [0, 1, 2, 3].map(|c| (b[c] as u32 * full / have).min(full))
            });
            for c in 0..4 {
                px[c] = ((px[c] as u32 * m + back[c] * (255 - m) + 127) / 255) as u8;
            }
        }
    });
}

/// Three box blurs, close to a Gaussian. The picture grows so the edges can spread.
pub fn blur(pix: Pixmap, radius: f32) -> Pixmap {
    let r = (radius / 2.0).round() as i64;
    if r < 1 {
        return pix;
    }
    let pad = r as u32 * 3;
    let Some(mut out) = Pixmap::new(pix.width() + pad * 2, pix.height() + pad * 2) else { return pix };
    out.draw_pixmap(pad as i32, pad as i32, pix.as_ref(), &PixmapPaint::default(), Transform::identity(), None);
    let (w, h) = (out.width() as usize, out.height() as usize);
    let mut a = out.data().to_vec();
    let mut b = vec![0; a.len()];
    for _ in 0..3 {
        // Blur rows, turning the picture, twice: rows then columns.
        pass(&a, &mut b, w, h, r);
        pass(&b, &mut a, h, w, r);
    }
    out.data_mut().copy_from_slice(&a);
    out
}

/// Box-blurs each row of `src` (w by h) and writes the result transposed into `dst`.
fn pass(src: &[u8], dst: &mut [u8], w: usize, h: usize, r: i64) {
    let n = (2 * r + 1) as u32;
    // Multiplying is faster than dividing, and as exact for sums this small.
    let share = (1u64 << 32).div_ceil(n as u64);
    let r = r as usize;
    let mut rows = vec![0; src.len()];
    rows.par_chunks_mut(w * 4).zip(src.par_chunks(w * 4)).for_each(|(out, row)| {
        let row = row.as_chunks::<4>().0;
        let mut sum = [n / 2; 4];
        row.iter().take(r + 1).for_each(|px| (0..4).for_each(|c| sum[c] += px[c] as u32));
        for (x, out) in out.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            *out = sum.map(|s| ((s as u64 * share) >> 32) as u8);
            if let Some(px) = row.get(x + r + 1) {
                (0..4).for_each(|c| sum[c] += px[c] as u32);
            }
            if x >= r {
                (0..4).for_each(|c| sum[c] -= row[x - r][c] as u32);
            }
        }
    });
    // Turned in blocks, which is kinder to the processor's cache.
    dst.par_chunks_mut(h * 4 * 16).enumerate().for_each(|(i, block)| {
        for y in 0..h {
            for (j, line) in block.chunks_exact_mut(h * 4).enumerate() {
                let from = (y * w + i * 16 + j) * 4;
                line[y * 4..y * 4 + 4].copy_from_slice(&rows[from..from + 4]);
            }
        }
    });
}
