//! Masks, outlines, shadows and transitions.
use crate::{effects, shapes};
use rayon::prelude::*;
use std::rc::Rc;
use studio_core::*;
use tiny_skia::{FillRule, Paint, PathBuilder, Pixmap, PixmapPaint, Transform};

/// Scales every channel of a premultiplied pixel, which changes only its opacity.
fn dim(px: &mut [u8], k: f32) {
    if k < 1.0 {
        px.iter_mut().for_each(|c| *c = (*c as f32 * k.max(0.0)).round() as u8);
    }
}

/// Calls `keep(x, y)` for each pixel centre and fades it by the result.
fn shade(pix: &mut Pixmap, keep: impl Fn(f32, f32) -> f32 + Sync) {
    let w = pix.width() as usize;
    pix.data_mut().par_chunks_exact_mut(w * 4).enumerate().for_each(|(y, row)| {
        for (x, px) in row.chunks_exact_mut(4).enumerate() {
            dim(px, keep(x as f32 + 0.5, y as f32 + 0.5));
        }
    });
}

/// How much of each pixel a soft shape covers, kept only where the shape is.
struct Cover {
    pix: Pixmap,
    /// Where the kept part starts, and its pixels for each pixel of the picture.
    from: (f32, f32),
    scale: f32,
}

impl Cover {
    /// `area` is what the shape can reach on a picture of `size`, as left, top, right and bottom.
    /// `draw` paints it white through a transform. `soft` is the width of its edge in pixels.
    fn new(
        area: [f32; 4],
        size: (f32, f32),
        soft: f32,
        draw: impl FnOnce(&mut Pixmap, &Paint, Transform),
    ) -> Option<Self> {
        // A very soft edge needs no fine picture.
        let scale = (8.0 / soft.max(1.0)).min(1.0);
        let edge = soft * 1.6 + 2.0 / scale;
        let from = ((area[0].max(0.0) - edge).floor(), (area[1].max(0.0) - edge).floor());
        let (w, h) = (area[2].min(size.0) + edge - from.0, area[3].min(size.1) + edge - from.1);
        if w <= 2.0 * edge - 2.0 || h <= 2.0 * edge - 2.0 {
            return None;
        }
        let mut pix = Pixmap::new((w * scale).ceil() as u32, (h * scale).ceil() as u32)?;
        let mut paint = Paint::default();
        paint.set_color_rgba8(255, 255, 255, 255);
        draw(&mut pix, &paint, Transform::from_translate(-from.0, -from.1).post_scale(scale, scale));
        let before = pix.width();
        let pix = effects::blur(pix, soft * scale / 2.0);
        let grown = (pix.width() - before) as f32 / 2.0 / scale;
        Some(Self { pix, from: (from.0 - grown, from.1 - grown), scale })
    }

    fn at(&self, x: f32, y: f32) -> f32 {
        let (x, y) = ((x - self.from.0) * self.scale - 0.5, (y - self.from.1) * self.scale - 0.5);
        let (w, h) = (self.pix.width() as i32, self.pix.height() as i32);
        let (i, j) = (x.floor() as i32, y.floor() as i32);
        if i < 0 || j < 0 || i + 1 >= w || j + 1 >= h {
            return 0.0;
        }
        let (fx, fy) = (x - i as f32, y - j as f32);
        let data = self.pix.data();
        let one = |i: i32, j: i32| data[((j * w + i) * 4 + 3) as usize] as f32 / 255.0;
        let across = |j: i32| one(i, j) + (one(i + 1, j) - one(i, j)) * fx;
        across(j) + (across(j + 1) - across(j)) * fy
    }
}

/// Left, top, right and bottom of some points.
fn bounds(points: &[[f32; 2]]) -> [f32; 4] {
    points.iter().fold([f32::MAX, f32::MAX, f32::MIN, f32::MIN], |b, [x, y]| {
        [b[0].min(*x), b[1].min(*y), b[2].max(*x), b[3].max(*y)]
    })
}

/// How much of each pixel of a picture of this size the eraser left, 0 to 255.
pub fn left_by(erased: &[Wipe], (w, h): (u32, u32)) -> Vec<u8> {
    let mut left = vec![255; w as usize * h as usize];
    let size = (w as f32, h as f32);
    for wipe in erased {
        let line: Vec<[f32; 2]> = wipe.points.iter().map(|[x, y]| [x * size.0, y * size.1]).collect();
        let Some(path) = shapes::trail(&line) else { continue };
        // The soft edge lies inside the width of the brush. Bringing back reaches a little further,
        // so that the same line leaves no trace of what was rubbed out.
        let width = (wipe.width * size.0).max(1.0);
        let soft = width * wipe.soft * 0.45;
        let [x0, y0, x1, y1] = bounds(&line);
        let r = width / 2.0;
        let area = [x0 - r, y0 - r, x1 + r, y1 + r];
        let cover = Cover::new(area, size, soft, |pix, paint, to| {
            pix.stroke_path(
                &path,
                paint,
                &shapes::round(if wipe.restore { width + soft * 0.3 } else { width - soft }),
                to,
                None,
            );
        });
        let Some(cover) = cover else { continue };
        // Nothing changes further out than this.
        let reach = |from: f32, to: f32, most: u32| {
            let end = (to + soft + 2.0).clamp(0.0, most as f32) as usize;
            ((from - soft - 2.0).clamp(0.0, most as f32) as usize).min(end)..end
        };
        let (across, down) = (reach(area[0], area[2], w), reach(area[1], area[3], h));
        left.par_chunks_exact_mut(w as usize).enumerate().filter(|(y, _)| down.contains(y)).for_each(|(y, row)| {
            for x in across.clone() {
                let c = cover.at(x as f32 + 0.5, y as f32 + 0.5);
                let now = row[x] as f32;
                row[x] = (now + (if wipe.restore { 255.0 } else { 0.0 } - now) * c).round() as u8;
            }
        });
    }
    left
}

/// Fades each pixel to the part of it that stays, 0 to 255, but not below `least`.
pub fn fade(pix: &mut Pixmap, left: &[u8], least: f32) {
    let w = pix.width() as usize;
    pix.data_mut().par_chunks_exact_mut(w * 4).zip(left.par_chunks_exact(w)).for_each(|(row, left)| {
        for (px, k) in row.chunks_exact_mut(4).zip(left) {
            dim(px, (*k as f32 / 255.0).max(least));
        }
    });
}

/// How much of each pixel of a picture of this size the shape `o` shows, 0 to 255.
pub fn shown_by(o: &Outline, (w, h): (u32, u32), density: f32) -> Vec<u8> {
    let size = (w as f32, h as f32);
    let line: Vec<[f32; 2]> =
        outline::line(&o.points, o.smooth).iter().map(|[x, y]| [x * size.0, y * size.1]).collect();
    let mut b = PathBuilder::new();
    for (i, [x, y]) in line.iter().enumerate() {
        if i == 0 {
            b.move_to(*x, *y);
        } else {
            b.line_to(*x, *y);
        }
    }
    b.close();
    let cover = b.finish().and_then(|path| {
        Cover::new(bounds(&line), size, o.feather * density, |pix, paint, to| {
            pix.fill_path(&path, paint, FillRule::Winding, to, None);
        })
    });
    let mut shown = vec![0; w as usize * h as usize];
    shown.par_chunks_exact_mut(w as usize).enumerate().for_each(|(y, row)| {
        for (x, out) in row.iter_mut().enumerate() {
            let k = cover.as_ref().map_or(0.0, |c| c.at(x as f32 + 0.5, y as f32 + 0.5));
            *out = ((if o.invert { 1.0 - k } else { k }) * 255.0).round() as u8;
        }
    });
    shown
}

pub fn mask(pix: &mut Pixmap, m: &Mask) {
    let (w, h) = (pix.width() as f32, pix.height() as f32);
    let (cx, cy) = (m.x * w, m.y * h);
    let (rx, ry) = ((m.width * w / 2.0).max(0.01), (m.height * h / 2.0).max(0.01));
    let soft = m.feather.max(1.0);
    let r = m.radius.clamp(0.0, rx.min(ry));
    shade(pix, |x, y| {
        let (dx, dy) = ((x - cx).abs(), (y - cy).abs());
        // Distance inside the edge, in pixels.
        let inside = match m.shape {
            MaskShape::Rect if r > 0.0 => {
                let (x, y) = (dx - rx + r, dy - ry + r);
                r - x.max(0.0).hypot(y.max(0.0)) - x.max(y).min(0.0)
            }
            MaskShape::Rect => (rx - dx).min(ry - dy),
            MaskShape::Ellipse => (1.0 - ((dx / rx).powi(2) + (dy / ry).powi(2)).sqrt()) * rx.min(ry),
        };
        let k = (inside / soft + 0.5).clamp(0.0, 1.0);
        if m.invert {
            1.0 - k
        } else {
            k
        }
    });
}

/// A number from 0 to 1 that looks random and is always the same for `a` and `b`.
pub fn scatter(a: u32, b: u32) -> f32 {
    let mut x = a.wrapping_mul(0x9E37_79B1) ^ b.wrapping_add(1).wrapping_mul(0x85EB_CA77);
    x = (x ^ (x >> 15)).wrapping_mul(0xC2B2_AE3D);
    x = (x ^ (x >> 13)).wrapping_mul(0x27D4_EB2F);
    (x ^ (x >> 16)) as f32 / u32::MAX as f32
}

/// Moves each line sideways by `by(y)` pixels and leaves nothing behind it.
fn tear(pix: &mut Pixmap, by: impl Fn(f32) -> f32) {
    let w = pix.width() as usize;
    for (y, line) in pix.data_mut().chunks_exact_mut(w * 4).enumerate() {
        let far = (by(y as f32).round() as isize).clamp(-(w as isize), w as isize);
        let (gap, size) = (far.unsigned_abs() * 4, w * 4);
        if far > 0 {
            line.copy_within(..size - gap, gap);
            line[..gap].fill(0);
        } else if far < 0 {
            line.copy_within(gap.., 0);
            line[size - gap..].fill(0);
        }
    }
}

/// Where a transition puts a layer at one moment.
pub struct Motion {
    pub dx: f32,
    pub dy: f32,
    pub scale: f32,
    pub opacity: f32,
    /// Degrees.
    pub turn: f32,
}

const STILL: Motion = Motion { dx: 0.0, dy: 0.0, scale: 1.0, opacity: 1.0, turn: 0.0 };

impl Motion {
    /// `since` is the time from the layer's start, or to its end.
    pub fn of(t: Option<Transition>, since: f32, pix: &mut Rc<Pixmap>, project: &Project) -> Self {
        let mut m = STILL;
        let Some(t) = t else { return m };
        let p = (since / t.seconds).clamp(0.0, 1.0);
        if p >= 1.0 {
            return m;
        }
        let p = p * p * (3.0 - 2.0 * p);
        let (w, h) = (project.width as f32, project.height as f32);
        let (pw, ph) = (pix.width() as f32, pix.height() as f32);
        match t.kind {
            TransitionKind::Fade => m.opacity = p,
            TransitionKind::SlideLeft => m.dx = (1.0 - p) * w,
            TransitionKind::SlideRight => m.dx = -(1.0 - p) * w,
            TransitionKind::SlideUp => m.dy = (1.0 - p) * h,
            TransitionKind::SlideDown => m.dy = -(1.0 - p) * h,
            TransitionKind::Zoom => (m.scale, m.opacity) = (p, p),
            TransitionKind::Bounce => {
                // Runs past full size, then settles.
                let back = p - 1.0;
                m.scale = (1.0 + 2.7 * back.powi(3) + 1.7 * back.powi(2)).max(0.0);
                m.opacity = (p * 3.0).min(1.0);
            }
            TransitionKind::Spin => (m.turn, m.scale, m.opacity) = ((p - 1.0) * 180.0, p, p),
            TransitionKind::Blur => {
                m.opacity = p;
                let radius = (1.0 - p) * pw.min(ph) * 0.15;
                *pix = Rc::new(effects::apply((**pix).clone(), &[Effect::Blur { radius }], &[], 1.0, 0));
            }
            TransitionKind::Wipe => shade(Rc::make_mut(pix), |x, _| (p * pw - x + 0.5).clamp(0.0, 1.0)),
            TransitionKind::WipeLeft => shade(Rc::make_mut(pix), |x, _| (p * pw - (pw - x) + 0.5).clamp(0.0, 1.0)),
            TransitionKind::WipeUp => shade(Rc::make_mut(pix), |_, y| (p * ph - (ph - y) + 0.5).clamp(0.0, 1.0)),
            TransitionKind::WipeDown => shade(Rc::make_mut(pix), |_, y| (p * ph - y + 0.5).clamp(0.0, 1.0)),
            TransitionKind::Open => {
                shade(Rc::make_mut(pix), |x, _| (p * pw / 2.0 - (x - pw / 2.0).abs() + 0.5).clamp(0.0, 1.0));
            }
            TransitionKind::Strips => {
                let strip = (pw / 8.0).max(1.0);
                shade(Rc::make_mut(pix), |x, _| (p * strip - x % strip + 0.5).clamp(0.0, 1.0) * (p * 20.0).min(1.0));
            }
            TransitionKind::Squares => {
                let side = (pw.max(ph) / 14.0).max(1.0);
                // Each square has its own moment, and fades in over a fifth of the time.
                shade(Rc::make_mut(pix), |x, y| {
                    let moment = scatter((x / side) as u32, (y / side) as u32) * 0.8;
                    ((p - moment) / 0.2).clamp(0.0, 1.0)
                });
            }
            TransitionKind::Flash => {
                m.opacity = (p * 5.0).min(1.0);
                let white = Effect::Tint { color: "#ffffff".into(), amount: 1.0 - p };
                *pix = Rc::new(effects::apply((**pix).clone(), &[white], &[], 1.0, 0));
            }
            TransitionKind::Glitch => {
                m.opacity = (p * 4.0).min(1.0);
                // The picture jumps 15 times a second.
                let (now, left) = ((since * 15.0) as u32, 1.0 - p);
                let red = Effect::RgbSplit { amount: (scatter(now, 1) - 0.5) * pw * 0.12 * left };
                let mut torn = effects::apply((**pix).clone(), &[red], &[], 1.0, 0);
                tear(&mut torn, |y| {
                    let band = (y / ph * 16.0) as u32;
                    let moves = scatter(band, now + 7) < 0.45;
                    if moves {
                        (scatter(band + 40, now) - 0.5) * pw * 0.4 * left
                    } else {
                        0.0
                    }
                });
                *pix = Rc::new(torn);
            }
            TransitionKind::Circle => {
                let radius = p * pw.hypot(ph) / 2.0;
                shade(Rc::make_mut(pix), |x, y| (radius - (x - pw / 2.0).hypot(y - ph / 2.0) + 0.5).clamp(0.0, 1.0));
            }
        }
        m
    }

    /// Where a repeating movement puts a layer `since` seconds after its start.
    pub fn repeating(motion: Option<studio_core::Motion>, since: f32, (w, h): (f32, f32)) -> Self {
        let Some(m) = motion else { return STILL };
        let turns = since * m.speed;
        let wave = (turns * std::f32::consts::TAU).sin();
        let side = w.min(h);
        match m.kind {
            MotionKind::Shake => {
                // Two waves that never line up look random but repeat exactly in every render.
                let x = (turns * 41.0).sin() + (turns * 67.3).sin();
                let y = (turns * 53.7).sin() + (turns * 29.1).sin();
                let reach = side * 0.06 * m.amount;
                Self { dx: x * reach, dy: y * reach, turn: x * y * 2.0 * m.amount, ..STILL }
            }
            MotionKind::Pulse => Self { scale: 1.0 + wave * 0.25 * m.amount, ..STILL },
            MotionKind::Float => Self { dy: wave * side * 0.3 * m.amount, ..STILL },
            MotionKind::Swing => Self { turn: wave * 30.0 * m.amount, ..STILL },
            MotionKind::Spin => Self { turn: (turns * 360.0) % 360.0, ..STILL },
        }
    }
}

/// Recolours every pixel along a line across the picture, keeping its coverage.
pub fn gradient(pix: &mut Pixmap, g: &Gradient) {
    let (from, to) = (parse_color(&g.from).unwrap_or([255; 4]), parse_color(&g.to).unwrap_or([255; 4]));
    let (w, h) = (pix.width() as f32, pix.height() as f32);
    let (sin, cos) = g.angle.to_radians().sin_cos();
    let length = (w * cos.abs() + h * sin.abs()).max(1.0);
    let width = pix.width() as usize;
    for (i, px) in pix.data_mut().chunks_exact_mut(4).enumerate() {
        if px[3] == 0 {
            continue;
        }
        let (x, y) = ((i % width) as f32 - w / 2.0, (i / width) as f32 - h / 2.0);
        let k = ((x * cos + y * sin) / length + 0.5).clamp(0.0, 1.0);
        let c = [0, 1, 2, 3].map(|i| from[i] as f32 + (to[i] as f32 - from[i] as f32) * k);
        let alpha = px[3] as f32 * c[3] / 255.0;
        px.copy_from_slice(&[c[0] * alpha / 255.0, c[1] * alpha / 255.0, c[2] * alpha / 255.0, alpha].map(|v| v as u8));
    }
}

/// Adds the outline and shadow, growing the picture evenly so that its centre stays put.
pub fn decorate(source: Pixmap, s: &Style) -> Pixmap {
    let shadow = parse_color(&s.shadow_color).unwrap_or([0; 4]);
    let has_shadow = shadow[3] > 0 && (s.shadow_x != 0.0 || s.shadow_y != 0.0 || s.shadow_blur > 0.0);
    if s.outline <= 0.0 && !has_shadow {
        return source;
    }
    let reach = if has_shadow { s.shadow_x.abs().max(s.shadow_y.abs()) + s.shadow_blur * 2.0 } else { 0.0 };
    let pad = (s.outline + reach).ceil() as u32 + 1;
    let (w, h) = (source.width() + pad * 2, source.height() + pad * 2);
    let Some(mut body) = Pixmap::new(w, h) else { return source };
    let paint = PixmapPaint::default();
    body.draw_pixmap(pad as i32, pad as i32, source.as_ref(), &paint, Transform::identity(), None);
    if s.outline > 0.0 {
        let mut ring = outline(&body, s.outline, parse_color(&s.outline_color).unwrap_or([0, 0, 0, 255]));
        ring.draw_pixmap(0, 0, body.as_ref(), &paint, Transform::identity(), None);
        body = ring;
    }
    if !has_shadow {
        return body;
    }
    let mut silhouette = body.clone();
    tint(&mut silhouette, shadow);
    // Blurring grows the picture; its centre does not move.
    let silhouette = effects::apply(silhouette, &[Effect::Blur { radius: s.shadow_blur }], &[], 1.0, 0);
    let Some(mut out) = Pixmap::new(w, h) else { return body };
    let grown = (silhouette.width() - w) as f32 / 2.0;
    let at = Transform::from_translate(s.shadow_x - grown, s.shadow_y - grown);
    out.draw_pixmap(0, 0, silhouette.as_ref(), &paint, at, None);
    out.draw_pixmap(0, 0, body.as_ref(), &paint, Transform::identity(), None);
    out
}

/// Gives every pixel one colour, keeping its coverage.
fn tint(pix: &mut Pixmap, [r, g, b, a]: [u8; 4]) {
    for px in pix.data_mut().chunks_exact_mut(4) {
        let alpha = px[3] as u32 * a as u32 / 255;
        let mix = |c: u8| (c as u32 * alpha / 255) as u8;
        px.copy_from_slice(&[mix(r), mix(g), mix(b), alpha as u8]);
    }
}

/// A silhouette grown by `radius`, found with a two-pass distance transform.
pub fn outline(pix: &Pixmap, radius: f32, color: [u8; 4]) -> Pixmap {
    let (w, h) = (pix.width() as usize, pix.height() as usize);
    let mut d: Vec<f32> =
        pix.data().chunks_exact(4).map(|p| if p[3] == 0 { f32::MAX } else { 1.0 - p[3] as f32 / 255.0 }).collect();
    let diagonal = std::f32::consts::SQRT_2;
    let mut relax = |x: usize, y: usize, dir: isize| {
        let i = y * w + x;
        for (ox, oy, cost) in [(-1, 0, 1.0), (0, -1, 1.0), (-1, -1, diagonal), (1, -1, diagonal)] {
            let (nx, ny) = (x as isize + ox * dir, y as isize + oy * dir);
            if nx >= 0 && ny >= 0 && (nx as usize) < w && (ny as usize) < h {
                d[i] = d[i].min(d[ny as usize * w + nx as usize] + cost);
            }
        }
    };
    for y in 0..h {
        for x in 0..w {
            relax(x, y, 1);
        }
    }
    for y in (0..h).rev() {
        for x in (0..w).rev() {
            relax(x, y, -1);
        }
    }
    let mut out = pix.clone();
    let [r, g, b, a] = color;
    for (px, d) in out.data_mut().chunks_exact_mut(4).zip(d) {
        let alpha = (radius - d + 1.0).clamp(0.0, 1.0) * a as f32 / 255.0;
        px.copy_from_slice(&[r, g, b, 255].map(|c| (c as f32 * alpha).round() as u8));
    }
    out
}
