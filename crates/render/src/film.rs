//! Every page of a project, one after another, in one video.
use crate::export::{encode, opaque};
use crate::{audio, media, Options, Renderer};
use std::path::Path;
use studio_core::*;
use tiny_skia::{Color, Pixmap, PixmapPaint, Transform};

/// How one page gives way to the next.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Turn {
    Cut,
    Fade,
    /// The next page pushes the last one out, from the right.
    Slide,
}

#[derive(Clone, Copy, Debug)]
pub struct Film {
    pub turn: Turn,
    /// Seconds for every page on which nothing moves or sounds. Without it each has its own length.
    pub still: Option<f32>,
}

impl Default for Film {
    fn default() -> Self {
        Self { turn: Turn::Fade, still: Some(5.0) }
    }
}

/// Seconds that a change of pages takes, at the start of the next page.
const TURN: f32 = 0.6;

/// A page and where its frames are.
struct Scene {
    page: Project,
    still: bool,
    first: u32,
    frames: u32,
}

/// Whether nothing on the open page changes or sounds while it is shown.
fn still(p: &Project) -> bool {
    let plain = |t: &Track| t.keys.is_empty();
    let quiet = |l: &Layer| {
        let media = matches!(
            l.content,
            Content::Video { .. } | Content::Audio { .. } | Content::Particles(_) | Content::Wave(_)
        );
        let tracks = [&l.x, &l.y, &l.scale, &l.rotation, &l.opacity, &l.z, &l.tilt_x, &l.tilt_y, &l.along];
        let reveal = l.appears() > 0.0;
        let whole = l.start <= 0.0 && l.end >= p.duration && l.fade_in <= 0.0 && l.fade_out <= 0.0;
        whole
            && !media
            && !reveal
            && tracks.into_iter().all(plain)
            && l.transition_in.is_none()
            && l.transition_out.is_none()
            && l.motion.is_none()
            && l.morphs.is_empty()
            && l.react.is_none()
            && l.outline.as_ref().is_none_or(|o| o.keys.is_empty())
            && !l.effects.iter().any(|e| matches!(e, Effect::Grain { .. }))
    };
    let camera = p.camera.iter().flat_map(|c| CameraProp::ALL.map(|prop| c.track(prop)));
    p.layers.iter().filter(|l| l.visible).all(quiet) && camera.into_iter().all(plain)
}

fn scenes(p: &Project, film: Film) -> Vec<Scene> {
    let mut first = 0;
    let pages = p.page_ids().into_iter().filter_map(|id| p.with_page(id));
    pages
        .map(|mut page| {
            page.pages.clear();
            let still = still(&page);
            let seconds = film.still.filter(|_| still).unwrap_or(page.duration);
            let frames = ((seconds * p.fps as f32).round() as u32).max(1);
            first += frames;
            Scene { page, still, first: first - frames, frames }
        })
        .collect()
}

/// Seconds that the film of all pages takes.
pub fn film_length(p: &Project, film: Film) -> f32 {
    scenes(p, film).iter().map(|s| s.frames).sum::<u32>() as f32 / p.fps.max(1) as f32
}

/// The page as a whole in the middle of a picture of this size.
fn fit(r: &mut Renderer, page: &Project, t: f32, (w, h): (u32, u32)) -> Result<Pixmap, String> {
    let zoom = (w as f32 / page.width as f32).min(h as f32 / page.height as f32);
    let frame = opaque(r.frame(page, t, zoom)?);
    if (frame.width(), frame.height()) == (w, h) {
        return Ok(frame);
    }
    let mut out = Pixmap::new(w, h).ok_or("canvas is too large")?;
    let [red, green, blue, _] = parse_color(&page.background).unwrap_or([0, 0, 0, 255]);
    out.fill(Color::from_rgba8(red, green, blue, 255));
    let middle = |outer: u32, inner: u32| (outer as i32 - inner as i32) / 2;
    let at = (middle(w, frame.width()), middle(h, frame.height()));
    out.draw_pixmap(at.0, at.1, frame.as_ref(), &PixmapPaint::default(), Transform::identity(), None);
    Ok(out)
}

/// Writes every page to one .mp4, in the size of the first. The file appears only when complete.
pub fn export_film(
    p: &Project,
    base: &Path,
    out: &Path,
    options: Options,
    film: Film,
    progress: &mut dyn FnMut(f32) -> bool,
) -> Result<(), String> {
    let mut p = p.clone();
    if options.fps > 0 {
        p.fps = options.fps.min(120);
    }
    let scenes = scenes(&p, film);
    let total = scenes.iter().map(|s| s.frames).sum();
    let seconds = |frames: u32| frames as f32 / p.fps as f32;
    let scale = |v: u32| ((v as f32 * options.scale.clamp(0.05, 4.0)).round() as u32).max(1);
    let front = &scenes.first().ok_or("no pages")?.page;
    let size = (scale(front.width), scale(front.height));
    let sounds: Vec<(&Project, f32)> = scenes.iter().map(|s| (&s.page, seconds(s.first))).collect();

    let mut renderer = Renderer::new(base);
    // The last picture of the page before, and the picture of a page that stays the same.
    let (mut before, mut kept): (Option<Pixmap>, Option<Pixmap>) = (None, None);
    let mut at = 0;
    let mut draw = |i: u32| {
        while i >= scenes[at].first + scenes[at].frames {
            at += 1;
            before = kept.take();
        }
        let s = &scenes[at];
        let since = i - s.first;
        if !s.still || kept.is_none() {
            let t = if s.still { s.page.best_moment() } else { seconds(since) };
            kept = Some(fit(&mut renderer, &s.page, t, size)?);
        }
        let now = kept.as_ref().ok_or("no picture")?;
        // A short page is not all change.
        let turn = (TURN * p.fps as f32).min(s.frames as f32 / 2.0);
        let part = (since + 1) as f32 / (turn + 1.0);
        let Some(mut out) = before.clone().filter(|_| part < 1.0 && film.turn != Turn::Cut) else {
            return Ok(now.clone());
        };
        let place = |out: &mut Pixmap, x: f32, picture: &Pixmap, opacity: f32| {
            let paint = PixmapPaint { opacity, ..PixmapPaint::default() };
            out.draw_pixmap(x.round() as i32, 0, picture.as_ref(), &paint, Transform::identity(), None);
        };
        if film.turn == Turn::Fade {
            place(&mut out, 0.0, now, part);
        } else {
            let (wide, part) = (size.0 as f32, part * part * (3.0 - 2.0 * part));
            if let Some(last) = &before {
                place(&mut out, -part * wide, last, 1.0);
            }
            place(&mut out, ((1.0 - part) * wide).max(0.0), now, 1.0);
        }
        Ok(opaque(out))
    };

    let part = out.with_extension("part.mp4");
    let made = encode(size, p.fps, total, &options, &part, &mut draw, progress, |command| {
        audio::add_pages(command, &sounds, base, 0.0, 1)
    });
    let result = made.and_then(|_| std::fs::rename(&part, out).map_err(|e| e.to_string()));
    if result.is_err() {
        media::discard(&part);
    }
    result
}
