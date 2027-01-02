//! Pictures that lie at a slant to the camera.
use crate::gpu::Way;
use rayon::prelude::*;
use studio_core::space::NEAREST;
use studio_core::Plane;
use tiny_skia::{FilterQuality, Pixmap, PixmapPaint, Transform};

/// How a picture lies on the canvas.
pub enum Place {
    /// Moved, scaled and turned.
    Flat(Transform),
    /// Seen from a side. The picture has `density` pixels for each of the layer's, and the canvas `zoom` for
    /// each of the project's.
    Slanted { plane: Plane, density: f32, zoom: f32 },
}

impl Place {
    /// Where `plane` has the picture, or None if that is behind the camera.
    pub fn of(picture: &Pixmap, plane: Plane, density: f32, zoom: f32) -> Option<Self> {
        let (w, h) = (picture.width() as f32, picture.height() as f32);
        if !plane.is_even() {
            return Some(Self::Slanted { plane, density, zoom });
        }
        let m = plane.there();
        if m[2][2] <= NEAREST {
            return None;
        }
        let at = |r: usize, c: usize| (m[r][c] / m[2][2]) as f32;
        let own = Transform::from_row(at(0, 0), at(1, 0), at(0, 1), at(1, 1), at(0, 2), at(1, 2));
        let transform = Transform::from_translate(-w / 2.0, -h / 2.0)
            .post_scale(1.0 / density, 1.0 / density)
            .post_concat(own)
            .post_scale(zoom, zoom);
        Some(Self::Flat(transform))
    }

    /// The way from the canvas to the picture's own pixels, for the graphics card.
    pub fn back(&self, picture: &Pixmap) -> Option<([[f32; 3]; 3], Way)> {
        match self {
            Self::Flat(t) => {
                let b = t.invert()?;
                let way = if t.is_translate() { Way::Moved } else { Way::Turned };
                Some(([[b.sx, b.kx, b.tx], [b.ky, b.sy, b.ty], [0.0, 0.0, 1.0]], way))
            }
            Self::Slanted { plane, density, zoom } => {
                let b = plane.back().map(|r| [r[0] / *zoom as f64, r[1] / *zoom as f64, r[2]]);
                let (k, half) = (*density as f64, [picture.width() as f64 / 2.0, picture.height() as f64 / 2.0]);
                let row = |r: usize| [0, 1, 2].map(|c| (b[r][c] * k + b[2][c] * half[r]) as f32);
                Some(([row(0), row(1), b[2].map(|v| v as f32)], Way::Slanted))
            }
        }
    }
}

pub fn draw(canvas: &mut Pixmap, picture: &Pixmap, paint: &PixmapPaint, place: &Place) {
    let (plane, density, zoom) = match place {
        Place::Flat(transform) => return super::draw(canvas, picture.as_ref(), paint, *transform),
        Place::Slanted { plane, density, zoom } => (plane, *density, *zoom),
    };
    let (w, h) = (picture.width() as f32, picture.height() as f32);
    let size = (canvas.width() as f32, canvas.height() as f32);
    // The part of the canvas it can reach: all of it if it goes past the camera.
    let corners = [(-0.5, -0.5), (0.5, -0.5), (0.5, 0.5), (-0.5, 0.5)]
        .map(|(x, y)| plane.to_canvas([x * w / density, y * h / density]).map(|[x, y]| [x * zoom, y * zoom]));
    let side = |axis: usize, whole: f32| -> (usize, usize) {
        let all: Option<Vec<f32>> = corners.iter().map(|c| c.map(|c| c[axis])).collect();
        let (low, high) = all.map_or((0.0, whole), |all| {
            (all.iter().copied().fold(f32::MAX, f32::min) - 1.0, all.iter().copied().fold(f32::MIN, f32::max) + 1.0)
        });
        (low.clamp(0.0, whole).floor() as usize, high.clamp(0.0, whole).ceil() as usize)
    };
    let ((left, right), (top, bottom)) = (side(0, size.0), side(1, size.1));
    if left >= right || top >= bottom {
        return;
    }
    let Some(mut seen) = Pixmap::new((right - left) as u32, (bottom - top) as u32) else { return };
    let back = plane.back();
    let row = (right - left) * 4;
    seen.data_mut().par_chunks_mut(row).enumerate().for_each(|(y, line)| {
        let y = ((top + y) as f64 + 0.5) / zoom as f64;
        for (x, px) in line.chunks_exact_mut(4).enumerate() {
            let x = ((left + x) as f64 + 0.5) / zoom as f64;
            let [u, v, near] = back.map(|r| r[0] * x + r[1] * y + r[2]);
            if near <= 0.0 || near * NEAREST >= 1.0 {
                continue;
            }
            let (u, v) = (u / near, v / near);
            let k = density as f64;
            let at = [(u * k) as f32 + w / 2.0, (v * k) as f32 + h / 2.0];
            // How far apart two neighbours on the canvas are in the picture.
            let step = k / near / zoom as f64;
            let go = |c: usize| {
                [((back[0][c] - u * back[2][c]) * step) as f32, ((back[1][c] - v * back[2][c]) * step) as f32]
            };
            let (right, down) = (go(0), go(1));
            let reach = (right[0].abs() + down[0].abs(), right[1].abs() + down[1].abs());
            if at[0] < -reach.0 || at[1] < -reach.1 || at[0] > w + reach.0 || at[1] > h + reach.1 {
                continue;
            }
            // Where the picture is seen much smaller, several of its places are mixed.
            let parts = |d: [f32; 2]| (d[0].hypot(d[1]) * 0.8).ceil().clamp(1.0, 6.0) as usize;
            let (across, along) = (parts(right), parts(down));
            let mut sum = [0.0; 4];
            for i in 0..across {
                let a = (i as f32 + 0.5) / across as f32 - 0.5;
                for j in 0..along {
                    let b = (j as f32 + 0.5) / along as f32 - 0.5;
                    let color = mixed(picture, at[0] + right[0] * a + down[0] * b, at[1] + right[1] * a + down[1] * b);
                    sum.iter_mut().zip(color).for_each(|(sum, c)| *sum += c);
                }
            }
            let count = (across * along) as f32;
            px.iter_mut().zip(sum).for_each(|(c, sum)| *c = (sum / count + 0.5) as u8);
        }
    });
    let paint = PixmapPaint { quality: FilterQuality::Nearest, ..*paint };
    super::draw(canvas, seen.as_ref(), &paint, Transform::from_translate(left as f32, top as f32));
}

/// The colour between four pixels. Outside the picture there is nothing.
fn mixed(picture: &Pixmap, x: f32, y: f32) -> [f32; 4] {
    let (w, h) = (picture.width() as i64, picture.height() as i64);
    let (x, y) = (x - 0.5, y - 0.5);
    let (x0, y0) = (x.floor(), y.floor());
    let (a, b) = (x - x0, y - y0);
    let data = picture.data();
    let mut sum = [0.0; 4];
    for (dx, dy, part) in [(0, 0, (1.0 - a) * (1.0 - b)), (1, 0, a * (1.0 - b)), (0, 1, (1.0 - a) * b), (1, 1, a * b)] {
        let (x, y) = (x0 as i64 + dx, y0 as i64 + dy);
        if part > 0.0 && x >= 0 && y >= 0 && x < w && y < h {
            let px = &data[(y * w + x) as usize * 4..][..4];
            sum.iter_mut().zip(px).for_each(|(sum, c)| *sum += *c as f32 * part);
        }
    }
    sum
}
