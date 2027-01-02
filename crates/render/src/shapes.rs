//! Outlines of the ready shapes, and freehand lines.
use studio_core::{parse_color, ShapeKind, Stroke as Line};
use tiny_skia::*;

pub fn fill(w: f32, h: f32, color: &str, path: Path) -> Option<Pixmap> {
    let mut pixmap = Pixmap::new(w.ceil() as u32, h.ceil() as u32)?;
    pixmap.fill_path(&path, &paint(color)?, FillRule::Winding, Transform::identity(), None);
    Some(pixmap)
}

fn paint(color: &str) -> Option<Paint<'static>> {
    let [r, g, b, a] = parse_color(color)?;
    let mut paint = Paint { anti_alias: true, ..Paint::default() };
    paint.set_color_rgba8(r, g, b, a);
    Some(paint)
}

pub fn ellipse(w: f32, h: f32) -> Option<Path> {
    Rect::from_xywh(0.0, 0.0, w, h).and_then(PathBuilder::from_oval)
}

pub fn rounded(w: f32, h: f32, radius: f32) -> Option<Path> {
    let r = radius.clamp(0.0, (w.min(h) / 2.0).max(0.0));
    // How far a cubic's handles reach to look like a circle.
    let k = r * 0.4477;
    let mut b = PathBuilder::new();
    b.move_to(r, 0.0);
    b.line_to(w - r, 0.0);
    b.cubic_to(w - k, 0.0, w, k, w, r);
    b.line_to(w, h - r);
    b.cubic_to(w, h - k, w - k, h, w - r, h);
    b.line_to(r, h);
    b.cubic_to(k, h, 0.0, h - k, 0.0, h - r);
    b.line_to(0.0, r);
    b.cubic_to(0.0, k, k, 0.0, r, 0.0);
    b.close();
    b.finish()
}

fn polygon(w: f32, h: f32, points: &[(f32, f32)]) -> Option<Path> {
    let mut b = PathBuilder::new();
    for (i, (x, y)) in points.iter().enumerate() {
        if i == 0 {
            b.move_to(x * w, y * h);
        } else {
            b.line_to(x * w, y * h);
        }
    }
    b.close();
    b.finish()
}

pub fn path(kind: ShapeKind, w: f32, h: f32) -> Option<Path> {
    match kind {
        ShapeKind::Triangle => polygon(w, h, &[(0.5, 0.0), (1.0, 1.0), (0.0, 1.0)]),
        ShapeKind::Diamond => polygon(w, h, &[(0.5, 0.0), (1.0, 0.5), (0.5, 1.0), (0.0, 0.5)]),
        ShapeKind::Hexagon => {
            polygon(w, h, &[(0.25, 0.0), (0.75, 0.0), (1.0, 0.5), (0.75, 1.0), (0.25, 1.0), (0.0, 0.5)])
        }
        ShapeKind::Star => {
            let point = |i: usize| {
                let angle = (i as f32 * 36.0 - 90.0).to_radians();
                let r = if i % 2 == 0 { 1.0 } else { 0.382 };
                // Stretched so that the star fills its box.
                (0.5 + angle.cos() * r * 0.5257, (1.0 + angle.sin() * r) / 1.809)
            };
            polygon(w, h, &(0..10).map(point).collect::<Vec<_>>())
        }
        ShapeKind::Arrow => {
            polygon(w, h, &[(0.0, 0.32), (0.6, 0.32), (0.6, 0.0), (1.0, 0.5), (0.6, 1.0), (0.6, 0.68), (0.0, 0.68)])
        }
        ShapeKind::Heart => {
            let mut b = PathBuilder::new();
            b.move_to(w * 0.5, h);
            b.cubic_to(w * 0.15, h * 0.72, 0.0, h * 0.52, 0.0, h * 0.28);
            b.cubic_to(0.0, h * -0.06, w * 0.4, h * -0.1, w * 0.5, h * 0.2);
            b.cubic_to(w * 0.6, h * -0.1, w, h * -0.06, w, h * 0.28);
            b.cubic_to(w, h * 0.52, w * 0.85, h * 0.72, w * 0.5, h);
            b.close();
            b.finish()
        }
        ShapeKind::Bubble => {
            let body = h * 0.8;
            let mut b = PathBuilder::new();
            b.push_path(&rounded(w, body, w.min(body) * 0.28)?);
            b.move_to(w * 0.22, body * 0.98);
            b.line_to(w * 0.45, body * 0.98);
            b.line_to(w * 0.2, h);
            b.close();
            b.finish()
        }
        ShapeKind::Line => rounded(w, h, h / 2.0),
    }
}

/// A line drawn by hand.
pub fn trail(points: &[[f32; 2]]) -> Option<Path> {
    let ([x, y], [to_x, to_y]) = (*points.first()?, *points.last()?);
    let mut b = PathBuilder::new();
    b.move_to(x, y);
    // Curves through the middles of the segments hide the corners between them.
    for pair in points.windows(2) {
        let [[ax, ay], [bx, by]] = [pair[0], pair[1]];
        b.quad_to(ax, ay, (ax + bx) / 2.0, (ay + by) / 2.0);
    }
    // A tap leaves a dot.
    b.line_to(to_x + if points.len() == 1 { 0.01 } else { 0.0 }, to_y);
    b.finish()
}

pub fn round(width: f32) -> Stroke {
    Stroke { width, line_cap: LineCap::Round, line_join: LineJoin::Round, ..Stroke::default() }
}

pub fn drawing(w: f32, h: f32, lines: &[Line]) -> Option<Pixmap> {
    let mut pixmap = Pixmap::new(w.ceil() as u32, h.ceil() as u32)?;
    for line in lines {
        let Some(paint) = paint(&line.color) else { continue };
        if let Some(path) = trail(&line.points) {
            pixmap.stroke_path(&path, &paint, &round(line.width), Transform::identity(), None);
        }
    }
    Some(pixmap)
}
