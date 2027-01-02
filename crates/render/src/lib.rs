//! Turns a project into pixels: one frame for the preview, all of them for export.
pub mod audio;
pub mod beats;
mod bend;
mod blend;
pub mod compose;
pub mod cutout;
mod effects;
pub mod enlarge;
mod export;
mod figures;
mod fill;
mod film;
pub mod fonts;
pub mod gpu;
mod heard;
pub mod layered;
pub mod lut;
pub mod media;
mod morph;
mod numbers;
mod particles;
mod pdf;
pub mod remove;
mod shapes;
pub mod sheets;
mod sizes;
mod skin;
mod space;
pub mod speed;
pub mod steady;
mod stretch;
mod style;
mod text;
pub mod track;
pub mod vector;
pub mod voice;
mod words;

pub use export::{export, hardware_encoder, Options};
pub use film::{export_film, film_length, Film, Turn};
pub use pdf::{export_pdf, export_pictures, sharpness};
pub use sizes::{export_sizes, resized, Covering};

use cutout::Find;
use rayon::prelude::*;
use space::Place;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::SystemTime;
use studio_core::morph::Between;
use studio_core::*;
use tiny_skia::{
    BlendMode, Color, FilterQuality, IntRect, Path as Path_, Pixmap, PixmapMut, PixmapPaint, PixmapRef, Transform,
};

/// Holds fonts, decoded pictures and open video decoders between frames.
pub struct Renderer {
    /// Folder that relative media paths start from.
    base: PathBuf,
    text: text::Text,
    media: media::Media,
    /// Each layer's finished picture, drawn again only when something in it changes.
    looks: HashMap<u64, Look>,
    /// What the eraser left of each layer, for its strokes and the size of its picture.
    wiped: HashMap<u64, Wiped>,
    /// What the free mask of each layer shows, in the same way.
    shapes: HashMap<u64, Shaped>,
    /// A layer to show with what was rubbed out of it, faintly.
    pub ghost: Option<u64>,
    luts: HashMap<String, Rc<lut::Lut>>,
    /// Pictures of the last frame that are on the graphics card.
    sent: Vec<(Rc<Pixmap>, gpu::Sheet)>,
    /// Natural size of each layer in the last frame, before its scale.
    pub sizes: Vec<(u64, (f32, f32))>,
}

struct Look {
    key: Key,
    natural: (f32, f32),
    picture: Rc<Pixmap>,
}

type Shaped = (Outline, (u32, u32), Rc<Vec<u8>>);
type Wiped = (Vec<Wipe>, (u32, u32), Rc<Vec<u8>>);

/// Everything that a layer's picture depends on.
struct Key {
    content: Content,
    crop: Crop,
    mask: Option<Mask>,
    /// The free shape as it is at the moment.
    outline: Option<Outline>,
    erased: Vec<Wipe>,
    /// What was rubbed out shows faintly.
    ghost: bool,
    cutout: Option<Cutout>,
    skin: Option<Skin>,
    effects: Vec<Effect>,
    style: Style,
    text_style: TextStyle,
    text_path: Option<TextPath>,
    /// How far the text has moved along its line.
    along: f32,
    /// On its way from one shape to another.
    morph: Option<Between>,
    /// What a sound wave shows.
    wave: Vec<f32>,
    gradient: Option<Gradient>,
    /// Picture pixels for each pixel of the layer: less than 1 when a small copy is enough.
    density: f32,
    /// Frame of a video, or of the project for effects that move.
    frame: u64,
    /// How much of a text has appeared.
    shown: usize,
    modified: Option<SystemTime>,
}

impl Key {
    fn same_but_content(&self, o: &Key) -> bool {
        (self.crop, self.mask, self.density, self.frame, self.shown, self.modified)
            == (o.crop, o.mask, o.density, o.frame, o.shown, o.modified)
            && self.effects == o.effects
            && self.style == o.style
            && self.outline == o.outline
            && self.erased == o.erased
            && self.ghost == o.ghost
            && self.cutout == o.cutout
            && self.skin == o.skin
            && self.text_style == o.text_style
            && self.text_path == o.text_path
            && self.along == o.along
            && self.morph == o.morph
            && self.wave == o.wave
            && self.gradient == o.gradient
    }
}

pub fn resolve(base: &Path, path: &str) -> PathBuf {
    base.join(path)
}

/// Side of the empty picture of a layer that draws nothing, to be taken hold of in the window.
const CONTROL: u32 = 100;

/// What the parents of a layer that lies flat on the canvas do to it.
fn along(p: &Project, l: &Layer, t: f32) -> Transform {
    p.carried(l, t).map_or(Transform::identity(), |f| {
        let [x, y, sx, kx, ky, sy] = [f.b[0], f.b[1], f.a[0][0], f.a[0][1], f.a[1][0], f.a[1][1]].map(|v| v as f32);
        Transform::from_row(sx, ky, kx, sy, x, y)
    })
}

/// The largest scale that a layer reaches, to choose how finely to read its file.
fn largest_scale(l: &Layer) -> f32 {
    let grows = l.react.as_ref().map_or(1.0, |r| 1.0 + r.size.max(0.0));
    l.scale.keys.iter().map(|k| k.v.abs()).fold(l.scale.value.abs(), f32::max) * grows
}

impl Renderer {
    pub fn new(base: impl Into<PathBuf>) -> Self {
        Self {
            base: base.into(),
            text: text::Text::new(),
            media: media::Media::default(),
            looks: HashMap::new(),
            wiped: HashMap::new(),
            shapes: HashMap::new(),
            ghost: None,
            luts: HashMap::new(),
            sent: Vec::new(),
            sizes: Vec::new(),
        }
    }

    /// Draws the frame at `t` seconds. `zoom` below 1 gives a faster, smaller preview.
    /// The pixels are premultiplied RGBA.
    pub fn frame(&mut self, p: &Project, t: f32, zoom: f32) -> Result<Pixmap, String> {
        let zoom = zoom.clamp(0.05, 4.0);
        let pushed = heard::pushed(p, &self.base, t);
        let p = pushed.as_ref().unwrap_or(p);
        let size = |v: u32| ((v as f32 * zoom).round() as u32).max(1);
        let mut canvas = Pixmap::new(size(p.width), size(p.height)).ok_or("canvas is too large")?;
        let [r, g, b, a] = parse_color(&p.background).unwrap_or([0, 0, 0, 255]);
        canvas.fill(Color::from_rgba8(r, g, b, a));
        let mut all = Vec::new();
        self.sizes.clear();
        self.looks.retain(|id, _| p.layer(*id).is_some());
        self.wiped.retain(|id, _| p.layer(*id).is_some());
        self.shapes.retain(|id, _| p.layer(*id).is_some());
        // A video that is off screen does not need its decoder.
        self.media.keep(|id| p.layer(id).is_some_and(|l| l.active(t)));

        for layer in p.layers.iter().filter(|l| l.active(t)) {
            let found = self.look(p, layer, t, zoom).map_err(|e| format!("layer '{}': {e}", layer.name))?;
            let Some((mut source, natural, density)) = found else { continue };
            self.sizes.push((layer.id, natural));
            let sway = style::Motion::repeating(layer.motion, t - layer.start, natural);
            let enter = style::Motion::of(layer.transition_in, t - layer.start, &mut source, p);
            let exit = style::Motion::of(layer.transition_out, layer.end - t, &mut source, p);
            // Leaving, a slide carries on in the direction it is named after.
            let (dx, dy) = (enter.dx - exit.dx + sway.dx, enter.dy - exit.dy + sway.dy);
            let here = Pose::of(layer, t);
            let scale = here.scale * enter.scale * exit.scale * sway.scale;
            let opacity = layer.opacity.at(t).clamp(0.0, 1.0) * layer.fade(t) * enter.opacity * exit.opacity;
            let opacity = opacity * p.let_through(layer, t) * layer.push.opacity;
            if opacity <= 0.0 || scale.abs() < 1e-3 {
                continue;
            }
            let paint = PixmapPaint {
                opacity,
                blend_mode: match layer.blend {
                    Blend::Normal => BlendMode::SourceOver,
                    Blend::Multiply => BlendMode::Multiply,
                    Blend::Screen => BlendMode::Screen,
                    Blend::Overlay => BlendMode::Overlay,
                    Blend::Add => BlendMode::Plus,
                    Blend::Darken => BlendMode::Darken,
                    Blend::Lighten => BlendMode::Lighten,
                    Blend::ColorDodge => BlendMode::ColorDodge,
                    Blend::ColorBurn => BlendMode::ColorBurn,
                    Blend::HardLight => BlendMode::HardLight,
                    Blend::SoftLight => BlendMode::SoftLight,
                    Blend::Difference => BlendMode::Difference,
                    Blend::Exclusion => BlendMode::Exclusion,
                    Blend::Hue => BlendMode::Hue,
                    Blend::Saturation => BlendMode::Saturation,
                    Blend::Color => BlendMode::Color,
                    Blend::Luminosity => BlendMode::Luminosity,
                },
                quality: FilterQuality::Bilinear,
            };
            if p.in_space(layer) {
                let pose = Pose {
                    x: layer.x.at(t) + dx,
                    y: layer.y.at(t) + dy,
                    scale,
                    rotation: here.rotation + sway.turn + enter.turn - exit.turn,
                    ..here
                };
                if let Some(plane) = Plane::new(p, layer, &pose, t) {
                    all.extend(Place::of(&source, plane, density, zoom).map(|place| (source, paint, place)));
                }
                continue;
            }
            let side = |flip: bool| if flip { -scale } else { scale } / density;
            let transform = Transform::from_translate(-(source.width() as f32) / 2.0, -(source.height() as f32) / 2.0)
                .post_scale(side(layer.flip_x), side(layer.flip_y))
                .post_rotate(here.rotation + sway.turn + enter.turn - exit.turn)
                .post_translate(layer.x.at(t) + dx, layer.y.at(t) + dy)
                .post_concat(along(p, layer, t))
                .post_scale(zoom, zoom);
            if transform.invert().is_none() {
                continue;
            }
            all.push((source, paint, Place::Flat(transform)));
        }
        if let Some(done) = self.on_card(&canvas, &all) {
            return Ok(done);
        }
        self.sent.clear();
        for (source, paint, place) in &all {
            if blend::by_light(paint.blend_mode) {
                blend::apart(&mut canvas, paint, |sheet, paint| space::draw(sheet, source, paint, place));
            } else {
                space::draw(&mut canvas, source, paint, place);
            }
        }
        Ok(canvas)
    }

    /// Lets the graphics card lay the pictures, if there is enough to do for it.
    fn on_card(&mut self, canvas: &Pixmap, all: &[(Rc<Pixmap>, PixmapPaint, Place)]) -> Option<Pixmap> {
        let card = gpu::card()?;
        // Canvas pixels to draw, each turned or scaled one counting once.
        let whole = (canvas.width() * canvas.height()) as f32;
        let work = |(source, _, place): &(Rc<Pixmap>, PixmapPaint, Place)| {
            let own = (source.width() * source.height()) as f32;
            match place {
                Place::Flat(t) if t.is_translate() => 0.5 * own.min(whole),
                Place::Flat(t) => (own * (t.sx * t.sy - t.kx * t.ky).abs()).min(whole),
                Place::Slanted { .. } => 4.0 * own.min(whole),
            }
        };
        if all.iter().map(work).sum::<f32>() < 4e6 {
            return None;
        }
        let mut laid = Vec::new();
        for (picture, paint, place) in all {
            let (back, way) = place.back(picture)?;
            laid.push(gpu::Laid { picture, opacity: paint.opacity, blend: paint.blend_mode, back, way });
        }
        let ground = u32::from_le_bytes(canvas.data()[..4].try_into().ok()?);
        card.compose((canvas.width(), canvas.height()), ground, &laid, &mut self.sent)
    }

    /// The layer's picture with everything but its place on the canvas, its natural size
    /// and its density, or None if it draws nothing.
    #[allow(clippy::type_complexity)]
    fn look(
        &mut self,
        p: &Project,
        layer: &Layer,
        t: f32,
        zoom: f32,
    ) -> Result<Option<(Rc<Pixmap>, (f32, f32), f32)>, String> {
        let mut key = Key {
            content: Content::Audio { path: String::new(), offset: 0.0, volume: 0.0 },
            crop: layer.crop,
            mask: layer.mask,
            erased: layer.erased.clone(),
            ghost: self.ghost == Some(layer.id),
            outline: layer.outline.as_ref().map(|o| Outline { points: o.at(t), keys: Vec::new(), ..*o }),
            cutout: layer.cutout.clone(),
            skin: layer.skin.clone(),
            effects: layer.effects.clone(),
            style: layer.style.clone(),
            text_style: layer.text_style.clone(),
            text_path: layer.text_path.clone(),
            along: if layer.text_path.is_some() { layer.along.at(t) } else { 0.0 },
            morph: layer.between(t),
            wave: if let Content::Wave(w) = &layer.content { heard::shown(p, &self.base, w, t) } else { Vec::new() },
            gradient: layer.gradient.clone(),
            density: 1.0,
            frame: 0,
            shown: usize::MAX,
            modified: None,
        };
        if layer.push.glow > 0.0 {
            key.effects.push(Effect::Glow { radius: 30.0, amount: layer.push.glow });
        }
        let moving = layer.effects.iter().any(|e| matches!(e, Effect::Grain { .. }));
        let seed = (t * p.fps as f32).round() as u64;
        if moving {
            key.frame = seed;
        }
        match &layer.content {
            Content::Audio { .. } => return Ok(None),
            Content::Image { path } | Content::Video { path, .. } => {
                let needed = zoom * largest_scale(layer) * p.nearest(layer);
                while key.density > 0.1 && key.density / 2.0 >= needed {
                    key.density /= 2.0;
                }
                if matches!(&layer.content, Content::Image { path } if vector::is_one(Path::new(path))) {
                    // Drawn as finely as it is seen.
                    while key.density < 4.0 && key.density < needed {
                        key.density *= 2.0;
                    }
                }
                key.modified = std::fs::metadata(resolve(&self.base, path)).and_then(|m| m.modified()).ok();
                if let Some(at) = layer.source_time(t) {
                    key.frame = media::frame_number(at, p.fps);
                }
            }
            Content::Particles(_) => {
                let needed = zoom * largest_scale(layer) * p.nearest(layer);
                while key.density > 0.1 && key.density / 2.0 >= needed {
                    key.density /= 2.0;
                }
                // They always move, in step with the project so that a cut clip goes on as before.
                key.frame = seed;
            }
            Content::Chart(Chart { grow, .. }) | Content::Table(Table { grow, .. }) => {
                // The same picture from the moment it is whole.
                let steps = (grow * p.fps as f32).ceil().max(1.0);
                let passed = ((t - layer.start) * p.fps as f32).round().clamp(0.0, steps);
                key.shown = if *grow > 0.0 { (passed / steps * 10_000.0) as usize } else { 10_000 };
            }
            Content::Text { text, .. } => {
                let st = &layer.text_style;
                let part = ((t - layer.start) / st.reveal_seconds).clamp(0.0, 1.0);
                key.shown = text::shown(text, st.reveal, part);
            }
            _ => {}
        }
        if let Some(look) = self.looks.get(&layer.id) {
            // The content is compared on its own, without copying it, as a drawing can be long.
            if look.key.content == layer.content && look.key.same_but_content(&key) {
                return Ok(Some((look.picture.clone(), look.natural, key.density)));
            }
        }
        key.content = layer.content.clone();

        let Some(mut picture) = self.source(layer, &key, p.fps)? else { return Ok(None) };
        // The grey file with the people or the skin, at this moment.
        let size = (picture.width(), picture.height());
        let mut grey = |what, path: &str, from: f32, to: f32| {
            let want = layer.source_time(t).map(|at| {
                let last = media::frame_number((to - from - 1.0 / cutout::FPS as f32).max(0.0), p.fps);
                media::frame_number((at - from).max(0.0), p.fps).min(last)
            });
            self.media.cutout(layer.id, what, &resolve(&self.base, path), want, p.fps, size, layer.reverse)
        };
        if let Some(s) = &layer.skin {
            let mask = grey(Find::Skin, &s.path, s.from, s.to)?;
            skin::retouch(&mut picture, &mask, s);
        }
        if let Some(c) = &layer.cutout {
            let mask = grey(Find::People, &c.path, c.from, c.to)?;
            effects::cut_out(&mut picture, &mask, c.blur * key.density, c.edge);
        }
        if !layer.erased.is_empty() {
            let size = (picture.width(), picture.height());
            let made = self.wiped.get(&layer.id).filter(|w| w.0 == layer.erased && w.1 == size).map(|w| w.2.clone());
            // Kept for the next frames of a video.
            let left = made.unwrap_or_else(|| {
                let left = Rc::new(style::left_by(&layer.erased, size));
                self.wiped.insert(layer.id, (layer.erased.clone(), size, left.clone()));
                left
            });
            style::fade(&mut picture, &left, if key.ghost { 0.3 } else { 0.0 });
        }
        if let Some(o) = &key.outline {
            let size = (picture.width(), picture.height());
            let made = self.shapes.get(&layer.id).filter(|s| s.0 == *o && s.1 == size).map(|s| s.2.clone());
            let shown = made.unwrap_or_else(|| {
                let shown = Rc::new(style::shown_by(o, size, key.density));
                self.shapes.insert(layer.id, (o.clone(), size, shown.clone()));
                shown
            });
            style::fade(&mut picture, &shown, 0.0);
        }
        let natural = (picture.width() as f32 / key.density, picture.height() as f32 / key.density);
        let mut picture = crop(picture, layer.crop);
        let natural = if layer.crop == Crop::default() {
            natural
        } else {
            (picture.width() as f32 / key.density, picture.height() as f32 / key.density)
        };
        if let Some(mask) = layer.mask {
            style::mask(
                &mut picture,
                &Mask { feather: mask.feather * key.density, radius: mask.radius * key.density, ..mask },
            );
        }
        let mut luts = Vec::new();
        for e in &layer.effects {
            if let Effect::Lut { path, .. } = e {
                luts.push(self.lut(path)?);
            }
        }
        picture = effects::apply(picture, &key.effects, &luts, key.density, seed);
        picture = style::decorate(picture, &layer.style.scaled(key.density));
        let picture = Rc::new(picture);
        let density = key.density;
        self.looks.insert(layer.id, Look { key, natural, picture: picture.clone() });
        Ok(Some((picture, natural, density)))
    }

    /// A colour table, read once.
    fn lut(&mut self, path: &str) -> Result<Rc<lut::Lut>, String> {
        if let Some(l) = self.luts.get(path) {
            return Ok(l.clone());
        }
        let lut = Rc::new(lut::Lut::open(&resolve(&self.base, path))?);
        self.luts.insert(path.to_string(), lut.clone());
        Ok(lut)
    }

    /// The layer's own picture, or None if it draws nothing.
    fn source(&mut self, layer: &Layer, key: &Key, fps: u32) -> Result<Option<Pixmap>, String> {
        let shape = |w: f32, h: f32, color: &str, path: Option<Path_>| {
            let mut pix = shapes::fill(w, h, color, path?)?;
            if let Some(g) = &layer.gradient {
                style::gradient(&mut pix, g);
            }
            Some(pix)
        };
        if let Some(m) = &key.morph {
            let mut pix = morph::between(m);
            if let (Some(pix), Some(g)) = (&mut pix, &layer.gradient) {
                style::gradient(pix, g);
            }
            return Ok(pix);
        }
        Ok(match &layer.content {
            Content::Rect { width, height, color, radius } => {
                shape(*width, *height, color, shapes::rounded(*width, *height, *radius))
            }
            Content::Ellipse { width, height, color } => {
                shape(*width, *height, color, shapes::ellipse(*width, *height))
            }
            Content::Shape { kind, width, height, color } => {
                shape(*width, *height, color, shapes::path(*kind, *width, *height))
            }
            Content::Drawing { width, height, strokes } => shapes::drawing(*width, *height, strokes),
            Content::Text { text, size, color, font } => {
                let st = &layer.text_style;
                // Drawn twice as large before it is bent, so that it stays sharp.
                let fine = if layer.text_path.is_some() && *size < 300.0 { 2.0 } else { 1.0 };
                let size = &(*size * fine);
                let mut pix = self.text.draw(text, *size, color, font, st, key.shown);
                let lines = self.text.words.first().zip(self.text.words.last()).map(|(a, b)| (a.line + b.line) / 2.0);
                if let (Some(pix), Some(g)) = (&mut pix, &layer.gradient) {
                    style::gradient(pix, g);
                }
                let pix = match pix {
                    Some(words) if !st.background.is_empty() => {
                        let (w, h) = (words.width() as f32, words.height() as f32);
                        let mut board =
                            shapes::rounded(w, h, size * 0.25).and_then(|r| shapes::fill(w, h, &st.background, r));
                        if let Some(b) = &mut board {
                            b.draw_pixmap(0, 0, words.as_ref(), &PixmapPaint::default(), Transform::identity(), None);
                        }
                        board
                    }
                    other => other,
                };
                match (&layer.text_path, pix) {
                    (Some(path), Some(pix)) => {
                        let line = lines.unwrap_or(pix.height() as f32 / 2.0);
                        let edge = text::edge(*size, st);
                        let straight = bend::Straight { picture: &pix, fine, edge, line };
                        bend::bend(&straight, path, st.align, *size / fine, key.along)
                    }
                    (_, pix) => pix,
                }
            }
            Content::Chart(c) => figures::chart(&mut self.text, c, key.shown as f32 / 10_000.0),
            Content::Table(c) => figures::table(&mut self.text, c, key.shown as f32 / 10_000.0),
            Content::Qr(c) => figures::qr(c),
            Content::Wave(w) => {
                let mut pix = heard::draw(w, &key.wave);
                if let (Some(pix), Some(g)) = (&mut pix, &layer.gradient) {
                    style::gradient(pix, g);
                }
                pix
            }
            Content::Control {} => Pixmap::new(CONTROL, CONTROL),
            Content::Particles(p) => particles::draw(p, key.frame as f32 / fps.max(1) as f32, key.density),
            Content::Image { path } => Some(self.media.image(&resolve(&self.base, path), key.density)?),
            Content::Video { path, .. } => {
                let file = resolve(&self.base, path);
                Some(self.media.video(layer.id, &file, key.frame, fps, key.density, layer.reverse)?)
            }
            Content::Audio { .. } => None,
        })
    }
}

/// Draws a picture on all processor cores, each taking some rows of the canvas.
fn draw(canvas: &mut Pixmap, picture: PixmapRef, paint: &PixmapPaint, transform: Transform) {
    let (width, height) = (canvas.width(), canvas.height());
    let rows = height.div_ceil(rayon::current_num_threads() as u32 * 2).max(32);
    let bytes = width as usize * 4;
    canvas.data_mut().par_chunks_mut(rows as usize * bytes).enumerate().for_each(|(i, band)| {
        let tall = (band.len() / bytes) as u32;
        if let Some(mut band) = PixmapMut::from_bytes(band, width, tall) {
            band.draw_pixmap(0, 0, picture, paint, transform.post_translate(0.0, -(i as f32 * rows as f32)), None);
        }
    });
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
