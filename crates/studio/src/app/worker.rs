//! Draws preview frames on another thread so the window stays responsive.
use eframe::egui;
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::Instant;
use studio_core::Project;
use studio_render::Renderer;

pub struct Job {
    pub project: Project,
    pub base: PathBuf,
    pub time: f32,
    pub zoom: f32,
    /// A layer to show with what was erased of it, faintly.
    pub ghost: Option<u64>,
}

type Asked = (Project, PathBuf, f32, f32, Option<u64>);

struct Frame {
    image: Result<egui::ColorImage, String>,
    sizes: Vec<(u64, (f32, f32))>,
    seconds: f32,
}

pub struct Worker {
    jobs: Sender<Job>,
    frames: Receiver<Frame>,
    /// What was last asked for, to skip identical frames.
    asked: Option<Asked>,
    texture: Option<egui::TextureHandle>,
    /// Natural size of each layer on screen, for picking with the pointer.
    pub sizes: Vec<(u64, (f32, f32))>,
    pub error: Option<String>,
    /// Time that frames take to draw, smoothed.
    pub seconds: f32,
    busy: bool,
}

impl Worker {
    pub fn new(ctx: egui::Context) -> Self {
        let (jobs, job_rx) = channel::<Job>();
        let (frame_tx, frames) = channel();
        std::thread::spawn(move || {
            let mut renderer: Option<(PathBuf, Renderer)> = None;
            while let Ok(job) = job_rx.recv() {
                if renderer.as_ref().is_none_or(|r| r.0 != job.base) {
                    renderer = Some((job.base.clone(), Renderer::new(&job.base)));
                }
                let Some((_, r)) = renderer.as_mut() else { continue };
                r.ghost = job.ghost;
                let from = Instant::now();
                let image = r.frame(&job.project, job.time, job.zoom).map(|f| {
                    let size = [f.width() as usize, f.height() as usize];
                    egui::ColorImage::from_rgba_premultiplied(size, f.data())
                });
                let frame = Frame { image, sizes: r.sizes.clone(), seconds: from.elapsed().as_secs_f32() };
                if frame_tx.send(frame).is_err() {
                    break;
                }
                ctx.request_repaint();
            }
        });
        Self { jobs, frames, asked: None, texture: None, sizes: Vec::new(), error: None, seconds: 0.0, busy: false }
    }

    pub fn size_of(&self, id: u64) -> Option<(f32, f32)> {
        self.sizes.iter().find(|s| s.0 == id).map(|s| s.1)
    }

    /// Takes a finished frame, then asks for a new one if anything changed.
    pub fn update(&mut self, ctx: &egui::Context, job: Job) -> Option<&egui::TextureHandle> {
        if let Ok(frame) = self.frames.try_recv() {
            self.busy = false;
            self.seconds = self.seconds * 0.8 + frame.seconds * 0.2;
            self.sizes = frame.sizes;
            match frame.image {
                Ok(image) => {
                    self.error = None;
                    match &mut self.texture {
                        Some(t) => t.set(image, egui::TextureOptions::LINEAR),
                        None => self.texture = Some(ctx.load_texture("frame", image, egui::TextureOptions::LINEAR)),
                    }
                }
                Err(e) => self.error = Some(e),
            }
        }
        let wanted = (job.project.clone(), job.base.clone(), job.time, job.zoom, job.ghost);
        if !self.busy && self.asked.as_ref() != Some(&wanted) {
            self.busy = self.jobs.send(job).is_ok();
            self.asked = Some(wanted);
        }
        self.texture.as_ref()
    }
}
