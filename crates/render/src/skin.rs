//! Retouches skin: softens small marks, brings patches closer to the colour around them, and lights it.
//! Edges stay, as a guided filter keeps what differs much.
use crate::cutout::average;
use rayon::prelude::*;
use studio_core::Skin;
use tiny_skia::Pixmap;

/// What differs less than this from what is around it is a mark on the skin, not an edge.
const MARK: f32 = 0.075;

/// `mask` is as large as `pix`, and white where the skin is.
pub fn retouch(pix: &mut Pixmap, mask: &Pixmap, skin: &Skin) {
    let (w, h) = (pix.width() as usize, pix.height() as usize);
    let shown = mask.data().par_chunks(4).map(|m| m[0] as f32 / 255.0).sum::<f32>();
    if shown < 64.0 || (skin.smooth, skin.even, skin.light) == (0.0, 0.0, 0.0) {
        return;
    }
    // By the size of the face and not of the picture, so that a small copy looks the same.
    let near = (shown.sqrt() / 28.0).clamp(1.0, w.max(h) as f32 / 40.0);
    // The means are found in a small copy, as they have no details.
    let by = ((near / 4.0).floor() as usize).clamp(1, 16);
    let (sw, sh) = (w.div_ceil(by), h.div_ceil(by));
    let (data, grey) = (pix.data(), mask.data());
    // Red, green, blue, and how much of it is skin.
    let mut small = vec![[0.0f32; 4]; sw * sh];
    small.par_chunks_mut(sw).enumerate().for_each(|(sy, row)| {
        for (sx, out) in row.iter_mut().enumerate() {
            let (mut sum, mut count) = ([0.0; 4], 0.0);
            for y in sy * by..((sy + 1) * by).min(h) {
                for x in sx * by..((sx + 1) * by).min(w) {
                    let i = (y * w + x) * 4;
                    let full = data[i + 3].max(1) as f32;
                    (0..3).for_each(|c| sum[c] += data[i + c] as f32 / full);
                    sum[3] += grey[i] as f32 / 255.0;
                    count += 1.0;
                }
            }
            *out = sum.map(|v| v / count);
        }
    });
    let r = (near / by as f32).round().max(1.0) as usize;
    let mean = |v: Vec<f32>, r: usize| average(&v, sw, sh, r.min(sw.max(sh)));
    // Every colour becomes `a` times itself and `b`: nearly the mean where it is even, itself at edges.
    let ab: Vec<[Vec<f32>; 2]> = (0..3)
        .into_par_iter()
        .map(|c| {
            let m = mean(small.iter().map(|p| p[c]).collect(), r);
            let square = mean(small.iter().map(|p| p[c] * p[c]).collect(), r);
            let a: Vec<f32> = m
                .iter()
                .zip(square)
                .map(|(m, s)| {
                    let spread = (s - m * m).max(0.0);
                    spread / (spread + MARK * MARK)
                })
                .collect();
            let b = a.iter().zip(&m).map(|(a, m)| m * (1.0 - a)).collect();
            [mean(a, r), mean(b, r)]
        })
        .collect();
    // The usual colour of the skin in a wider place around.
    let wide = r * 5;
    let under = mean(small.iter().map(|p| p[3]).collect(), wide);
    let usual: Vec<Vec<f32>> = (0..3)
        .into_par_iter()
        .map(|c| {
            let sum = mean(small.iter().map(|p| p[c] * p[3]).collect(), wide);
            sum.iter().zip(&under).map(|(s, u)| s / u.max(1e-4)).collect()
        })
        .collect();

    pix.data_mut().par_chunks_mut(w * 4).enumerate().for_each(|(y, row)| {
        let at = |v: usize, by: usize, most: usize| {
            let v = ((v as f32 + 0.5) / by as f32 - 0.5).clamp(0.0, (most - 1) as f32);
            let first = (v as usize).min(most - 1);
            (first, (first + 1).min(most - 1), v - first as f32)
        };
        let (y0, y1, fy) = at(y, by, sh);
        for (x, px) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let m = grey[(y * w + x) * 4] as f32 / 255.0;
            if m < 0.004 || px[3] == 0 {
                continue;
            }
            let (x0, x1, fx) = at(x, by, sw);
            let pick = |v: &[f32]| {
                let line = |y: usize| v[y * sw + x0] * (1.0 - fx) + v[y * sw + x1] * fx;
                line(y0) * (1.0 - fy) + line(y1) * fy
            };
            let full = px[3] as f32;
            let was = [0, 1, 2].map(|c| px[c] as f32 / full);
            let mut now = was;
            for c in 0..3 {
                let soft = pick(&ab[c][0]) * was[c] + pick(&ab[c][1]);
                // A little of the grain stays at the most, or skin looks like plastic.
                now[c] += (soft - was[c]) * skin.smooth * 0.85;
            }
            if skin.even > 0.0 && pick(&under) > 0.02 {
                let around = [0, 1, 2].map(|c| pick(&usual[c]));
                let light = |v: [f32; 3]| v[0] * 0.3 + v[1] * 0.59 + v[2] * 0.11;
                let (own, other) = (light(now), light(around).max(0.01));
                for c in 0..3 {
                    // The colour around in this pixel's own light; the light itself moves only a little.
                    let to = around[c] * (own / other) + (other - own) * 0.25;
                    now[c] += (to - now[c]) * skin.even * 0.8;
                }
            }
            for c in 0..3 {
                let v = now[c].clamp(0.0, 1.0);
                // Black and white stay.
                let lit = v + skin.light * 0.5 * v * (1.0 - v);
                let out = was[c] + (lit - was[c]) * m;
                px[c] = (out.clamp(0.0, 1.0) * full).round() as u8;
            }
        }
    });
}
