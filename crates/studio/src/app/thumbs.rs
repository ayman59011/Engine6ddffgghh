//! Small pictures for the library and the timeline, drawn on other threads.
use super::catalog;
use crate::facts::{self, Facts};
use eframe::egui::{self, TextureHandle};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex};
use studio_core::*;
use studio_render::{media, Renderer};
use tiny_skia::Pixmap;

type Job = Box<dyn FnOnce(&mut Renderer) -> Option<Pixmap> + Send>;

#[derive(Default)]
struct Queue {
    /// The newest request first, as it is what the user is looking at.
    jobs: Mutex<Vec<(String, Job)>>,
    wake: Condvar,
    done: Mutex<Vec<(String, Option<Pixmap>)>>,
    facts: Mutex<HashMap<PathBuf, Facts>>,
}

pub struct Thumbs {
    queue: Arc<Queue>,
    ready: HashMap<String, Option<TextureHandle>>,
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Frames in the moving preview of a card.
pub const FRAMES: usize = 14;

impl Thumbs {
    pub fn new(ctx: &egui::Context) -> Self {
        let queue = Arc::new(Queue::default());
        for _ in 0..2 {
            let (queue, ctx) = (queue.clone(), ctx.clone());
            std::thread::spawn(move || {
                let mut renderer = None;
                loop {
                    let (key, job) = {
                        let mut jobs = lock(&queue.jobs);
                        loop {
                            match jobs.pop() {
                                Some(job) => break job,
                                None => jobs = queue.wake.wait(jobs).unwrap_or_else(|e| e.into_inner()),
                            }
                        }
                    };
                    let picture = job(renderer.get_or_insert_with(|| Renderer::new(".")));
                    lock(&queue.done).push((key, picture));
                    ctx.request_repaint();
                }
            });
        }
        Self { queue, ready: HashMap::new() }
    }

    /// Call once a frame.
    pub fn update(&mut self, ctx: &egui::Context) {
        for (key, picture) in lock(&self.queue.done).drain(..) {
            let texture = picture.map(|p| {
                let size = [p.width() as usize, p.height() as usize];
                let image = egui::ColorImage::from_rgba_premultiplied(size, p.data());
                ctx.load_texture(&key, image, egui::TextureOptions::LINEAR)
            });
            self.ready.insert(key, texture);
        }
    }

    fn ask(&mut self, key: &str, job: impl FnOnce(&mut Renderer) -> Option<Pixmap> + Send + 'static) {
        if !self.ready.contains_key(key) {
            self.ready.insert(key.into(), None);
            lock(&self.queue.jobs).push((key.into(), Box::new(job)));
            self.queue.wake.notify_one();
        }
    }

    /// A design's picture at `rest` seconds, or moving through its time while `playing`.
    pub fn design(
        &mut self,
        ctx: &egui::Context,
        key: &str,
        rest: f32,
        playing: bool,
        make: impl Fn() -> Project,
    ) -> Option<&TextureHandle> {
        let still = format!("{key}/rest");
        let zoom = |p: &Project| 192.0 / p.width.max(p.height) as f32;
        if !self.ready.contains_key(&still) {
            let p = make();
            self.ask(&still, move |r| r.frame(&p, rest, zoom(&p)).ok());
        }
        if playing {
            let name = |i: usize| format!("{key}/{i}");
            if !self.ready.contains_key(&name(0)) {
                let p = make();
                for i in (0..FRAMES).rev() {
                    let (p, t) = (p.clone(), p.duration * (i as f32 + 0.3) / FRAMES as f32);
                    self.ask(&name(i), move |r| r.frame(&p, t, zoom(&p)).ok());
                }
            }
            ctx.request_repaint_after(std::time::Duration::from_millis(60));
            let now = (ctx.input(|i| i.time) * 9.0) as usize % FRAMES;
            if (0..FRAMES).all(|i| self.ready.get(&name(i)).is_some_and(Option::is_some)) {
                return self.ready.get(&name(now))?.as_ref();
            }
        }
        self.ready.get(&still)?.as_ref()
    }

    /// The open page of what `make` gives, as a still. `version` changes when the page does, and the picture
    /// before stays until the new one is there.
    pub fn page(&mut self, of: &str, version: u64, make: impl Fn() -> Project) -> Option<&TextureHandle> {
        let key = format!("{of}{version}");
        if self.ready.get(&key).is_some_and(Option::is_some) {
            self.ready.retain(|k, _| !k.starts_with(of) || *k == key);
            return self.ready.get(&key)?.as_ref();
        }
        if !self.ready.contains_key(&key) {
            let p = make();
            self.ask(&key, move |r| r.frame(&p, p.best_moment(), 200.0 / p.width.max(p.height) as f32).ok());
        }
        self.ready.iter().find(|(k, t)| k.starts_with(of) && t.is_some())?.1.as_ref()
    }

    /// The project at `t` in another picture size. `version` changes when the project does.
    pub fn sized(
        &mut self,
        version: &str,
        size: (u32, u32),
        fill: bool,
        t: f32,
        project: &Project,
    ) -> Option<&TextureHandle> {
        let now = format!("size:{version}:");
        let key = format!("{now}{size:?}:{fill}");
        if !self.ready.contains_key(&key) {
            self.ready.retain(|k, _| !k.starts_with("size:") || k.starts_with(&now));
            let p = project.clone();
            self.ask(&key, move |r| {
                let covering = if fill { r.covering(&p).ok()? } else { Vec::new() };
                let p = studio_render::resized(&p, size, &covering).ok()?;
                r.frame(&p, t, 192.0 / size.0.max(size.1) as f32).ok()
            });
        }
        self.ready.get(&key)?.as_ref()
    }

    /// Picture `index` of `count` spread over a file.
    pub fn file(&mut self, path: &Path, seconds: f32, index: usize, count: usize) -> Option<&TextureHandle> {
        let key = format!("{}#{index}/{count}", path.display());
        if !self.ready.contains_key(&key) {
            let path = path.to_path_buf();
            self.ask(&key, move |_| {
                let at = seconds * index as f32 / count.max(1) as f32;
                media::thumbnail(&path, at, 90).ok()
            });
        }
        self.ready.get(&key)?.as_ref()
    }

    pub fn sticker(&mut self, name: &'static str) -> Option<&TextureHandle> {
        let key = format!("sticker:{name}");
        self.ask(&key, move |_| media::thumbnail_of(crate::shelf::picture(name)?, 96).ok());
        self.ready.get(&key)?.as_ref()
    }

    /// Length and size of a file, once read.
    pub fn facts(&mut self, path: &Path) -> Option<Facts> {
        if let Some(f) = lock(&self.queue.facts).get(path) {
            return Some(*f);
        }
        let (queue, file) = (self.queue.clone(), path.to_path_buf());
        self.ask(&format!("facts:{}", path.display()), move |_| {
            let facts = facts::read(&file).unwrap_or_default();
            lock(&queue.facts).insert(file, facts);
            None
        });
        None
    }

    /// Forgets failures, for example after ffmpeg was installed.
    pub fn retry(&mut self) {
        self.ready.retain(|_, t| t.is_some());
        lock(&self.queue.facts).retain(|_, f| *f != Facts::default());
    }

    pub fn effect(&mut self, ctx: &egui::Context, name: &str, list: &[Effect]) -> Option<&TextureHandle> {
        let list = list.to_vec();
        self.design(ctx, &format!("effect:{name}"), 0.0, false, move || {
            let mut p = catalog::sample();
            for id in 1..p.next_id {
                // The green screen has nothing green to remove here, so it takes the sky.
                let effects = list.iter().map(|e| match e {
                    Effect::ChromaKey { .. } => Effect::ChromaKey { color: "#a58fb5".into(), tolerance: 0.3 },
                    Effect::Blur { .. } => Effect::Blur { radius: 6.0 },
                    Effect::Pixelate { .. } => Effect::Pixelate { size: 8.0 },
                    e => e.clone(),
                });
                let _ = apply(&mut p, Command::SetEffects { id, effects: effects.collect() });
            }
            p
        })
    }
}
