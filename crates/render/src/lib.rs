//! Turns a project into pixels: one frame for the preview, all of them for export.
pub mod audio;
mod effects;
mod export;
mod media;
mod style;
mod text;

pub use export::export;

use std::path::{Path, PathBuf};
use studio_core::*;
use tiny_skia::*;

/// Holds fonts, decoded pictures and open video decoders between frames.
pub struct Renderer {
    /// Folder that relative media paths start from.
    base: PathBuf,
    text: text::Text,
    media: media::Media,
}

pub fn resolve(base: &Path, path: &str) -> PathBuf {
    base.join(path)
}

impl Renderer {
    pub fn new(base: impl Into<PathBuf>) -> Self {
        Self { base: base.into(), text: text::Text::new(), media: media::Media::default() }
    }

    /// Draws the frame at `t` seconds. `zoom` below 1 gives a faster, smaller preview.
    /// The pixels are premultiplied RGBA.
    pub fn frame(&mut self, p: &Project, t: f32, zoom: f32) -> Result<Pixmap, String> {
        let zoom = zoom.clamp(0.05, 1.0);
        let size = |v: u32| ((v as f32 * zoom).round() as u32).max(1);
        let mut canvas = Pixmap::new(size(p.width), size(p.height)).ok_or("canvas is too large")?;
        let [r, g, b, a] = parse_color(&p.background).unwrap_or([0, 0, 0, 255]);
        canvas.fill(Color::from_rgba8(r, g, b, a));

        for layer in p.layers.iter().filter(|l| l.active(t)) {
            let opacity = layer.opacity.at(t).clamp(0.0, 1.0) * layer.fade(t);
            let scale = layer.scale.at(t);
            if opacity <= 0.0 || scale.abs() < 1e-3 {
                continue;
            }
            let Some(mut source) = self.source(layer, t, p.fps).map_err(|e| format!("layer '{}': {e}", layer.name))?
            else {
                continue;
            };
            if let Some(mask) = layer.mask {
                style::mask(&mut source, &mask);
            }
            source = effects::apply(source, &layer.effects);
            source = style::decorate(source, &layer.style);
            let enter = style::Motion::of(layer.transition_in, t - layer.start, &mut source, p);
            let exit = style::Motion::of(layer.transition_out, layer.end - t, &mut source, p);
            // Leaving, a slide carries on in the direction it is named after.
            let (dx, dy) = (enter.dx - exit.dx, enter.dy - exit.dy);
            let (scale, opacity) = (scale * enter.scale * exit.scale, opacity * enter.opacity * exit.opacity);
            if scale.abs() < 1e-3 {
                continue;
            }
            let transform = Transform::from_translate(-(source.width() as f32) / 2.0, -(source.height() as f32) / 2.0)
                .post_scale(scale, scale)
                .post_rotate(layer.rotation.at(t))
                .post_translate(layer.x.at(t) + dx, layer.y.at(t) + dy)
                .post_scale(zoom, zoom);
            let paint = PixmapPaint {
                opacity,
                blend_mode: match layer.blend {
                    Blend::Normal => BlendMode::SourceOver,
                    Blend::Multiply => BlendMode::Multiply,
                    Blend::Screen => BlendMode::Screen,
                    Blend::Overlay => BlendMode::Overlay,
                    Blend::Add => BlendMode::Plus,
                },
                quality: FilterQuality::Bilinear,
            };
            canvas.draw_pixmap(0, 0, source.as_ref(), &paint, transform, None);
        }
        Ok(canvas)
    }

    /// The layer's own picture at its natural size, or None if it draws nothing.
    fn source(&mut self, layer: &Layer, t: f32, fps: u32) -> Result<Option<Pixmap>, String> {
        let picture = match &layer.content {
            Content::Rect { width, height, color, radius } => {
                shape(*width, *height, color, |w, h| rounded(w, h, *radius))
            }
            Content::Ellipse { width, height, color } => {
                shape(*width, *height, color, |w, h| Rect::from_xywh(0.0, 0.0, w, h).and_then(PathBuilder::from_oval))
            }
            Content::Text { text, size, color, font } => self.text.draw(text, *size, color, font),
            Content::Image { path } => Some(self.media.image(&resolve(&self.base, path))?),
            Content::Video { path, .. } => {
                let at = layer.source_time(t).unwrap_or(0.0);
                Some(self.media.video(layer.id, &resolve(&self.base, path), at, fps)?)
            }
            Content::Audio { .. } => None,
        };
        Ok(picture.map(|p| crop(p, layer.crop)))
    }

    /// Natural size of a layer at `t`, before its scale. Used to pick layers on the canvas.
    pub fn size_of(&mut self, layer: &Layer, t: f32, fps: u32) -> Option<(f32, f32)> {
        let p = self.source(layer, t, fps).ok()??;
        Some((p.width() as f32, p.height() as f32))
    }
}

fn crop(pix: Pixmap, c: Crop) -> Pixmap {
    if c == Crop::default() {
        return pix;
    }
    let (w, h) = (pix.width() as f32, pix.height() as f32);
    let (x, y) = ((c.left * w) as i32, (c.top * h) as i32);
    let size = (((1.0 - c.left - c.right) * w) as u32, ((1.0 - c.top - c.bottom) * h) as u32);
    IntRect::from_xywh(x, y, size.0.max(1), size.1.max(1)).and_then(|r| pix.clone_rect(r)).unwrap_or(pix)
}

fn shape(w: f32, h: f32, color: &str, path: impl Fn(f32, f32) -> Option<Path_>) -> Option<Pixmap> {
    let mut pixmap = Pixmap::new(w.ceil() as u32, h.ceil() as u32)?;
    let [r, g, b, a] = parse_color(color)?;
    let mut paint = Paint { anti_alias: true, ..Paint::default() };
    paint.set_color_rgba8(r, g, b, a);
    pixmap.fill_path(&path(w, h)?, &paint, FillRule::Winding, Transform::identity(), None);
    Some(pixmap)
}

type Path_ = tiny_skia::Path;

fn rounded(w: f32, h: f32, radius: f32) -> Option<Path_> {
    let r = radius.clamp(0.0, w.min(h) / 2.0);
    let mut b = PathBuilder::new();
    b.move_to(r, 0.0);
    b.line_to(w - r, 0.0);
    b.quad_to(w, 0.0, w, r);
    b.line_to(w, h - r);
    b.quad_to(w, h, w - r, h);
    b.line_to(r, h);
    b.quad_to(0.0, h, 0.0, h - r);
    b.line_to(0.0, r);
    b.quad_to(0.0, 0.0, r, 0.0);
    b.close();
    b.finish()
}
