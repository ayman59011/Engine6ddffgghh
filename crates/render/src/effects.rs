use rayon::prelude::*;
use studio_core::{parse_color, Effect};
use tiny_skia::{Pixmap, PixmapPaint, Transform};

const MAX_BLUR: f32 = 200.0;

pub fn apply(mut pix: Pixmap, effects: &[Effect]) -> Pixmap {
    for e in effects {
        match e {
            Effect::Blur { radius } => pix = blur(pix, radius.clamp(0.0, MAX_BLUR)),
            Effect::Pixelate { size } => pixelate(&mut pix, size.clamp(1.0, 500.0) as usize),
            _ => colour(&mut pix, e),
        }
    }
    pix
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
    pix.data_mut().par_chunks_exact_mut(4).enumerate().for_each(|(i, px)| {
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
            Effect::Blur { .. } | Effect::Pixelate { .. } => {}
        }
        for i in 0..3 {
            px[i] = (c[i].clamp(0.0, 1.0) * alpha * 255.0).round() as u8;
        }
        px[3] = (alpha * 255.0).round() as u8;
    });
}

/// Each block takes the colour of its middle pixel.
fn pixelate(pix: &mut Pixmap, block: usize) {
    let (w, h) = (pix.width() as usize, pix.height() as usize);
    let source = pix.data().to_vec();
    for (i, px) in pix.data_mut().chunks_exact_mut(4).enumerate() {
        let middle = |v: usize, max: usize| (v / block * block + block / 2).min(max - 1);
        let at = (middle(i / w, h) * w + middle(i % w, w)) * 4;
        px.copy_from_slice(&source[at..at + 4]);
    }
}

/// Three box blurs, close to a Gaussian. The picture grows so the edges can spread.
fn blur(pix: Pixmap, radius: f32) -> Pixmap {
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
    for y in 0..h {
        let row = &src[y * w * 4..(y + 1) * w * 4];
        let at = |x: i64, c: usize| if x < 0 || x >= w as i64 { 0 } else { row[x as usize * 4 + c] as u32 };
        let mut sum = [0u32; 4];
        for c in 0..4 {
            sum[c] = (-r..=r).map(|x| at(x, c)).sum();
        }
        for x in 0..w {
            for c in 0..4 {
                dst[(x * h + y) * 4 + c] = ((sum[c] + n / 2) / n) as u8;
                sum[c] = sum[c] + at(x as i64 + r + 1, c) - at(x as i64 - r, c);
            }
        }
    }
}
