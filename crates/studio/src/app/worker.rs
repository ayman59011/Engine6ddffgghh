//! Draws preview frames on another thread so the window stays responsive.
use eframe::egui;
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, Sender};
use studio_core::Project;
use studio_render::Renderer;

pub struct Job {
    pub project: Project,
    pub base: PathBuf,
    pub time: f32,
    pub zoom: f32,
}

pub struct Frame {
    pub image: Result<egui::ColorImage, String>,
    /// Natural size of each layer on screen, for picking with the pointer.
    pub sizes: Vec<(u64, (f32, f32))>,
}

pub struct Worker {
    jobs: Sender<Job>,
    frames: Receiver<Frame>,
    /// What was last asked for, to skip identical frames.
    asked: Option<(Project, PathBuf, f32, f32)>,
    texture: Option<egui::TextureHandle>,
    pub sizes: Vec<(u64, (f32, f32))>,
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
                let p = &job.project;
                let image = r.frame(p, job.time, job.zoom).map(|f| {
                    let size = [f.width() as usize, f.height() as usize];
                    egui::ColorImage::from_rgba_premultiplied(size, f.data())
                });
                let sizes = p
                    .layers
                    .iter()
                    .filter(|l| l.active(job.time))
                    .filter_map(|l| Some((l.id, r.size_of(l, job.time, p.fps)?)))
                    .collect();
                if frame_tx.send(Frame { image, sizes }).is_err() {
                    break;
                }
                ctx.request_repaint();
            }
        });
        Self { jobs, frames, asked: None, texture: None, sizes: Vec::new(), busy: false }
    }

    /// Takes a finished frame, then asks for a new one if anything changed.
    pub fn update(&mut self, ctx: &egui::Context, job: Job, message: &mut String) -> Option<&egui::TextureHandle> {
        if let Ok(frame) = self.frames.try_recv() {
            self.busy = false;
            self.sizes = frame.sizes;
            match frame.image {
                Ok(image) => match &mut self.texture {
                    Some(t) => t.set(image, egui::TextureOptions::LINEAR),
                    None => self.texture = Some(ctx.load_texture("frame", image, egui::TextureOptions::LINEAR)),
                },
                Err(e) => *message = e,
            }
        }
        let wanted = (job.project.clone(), job.base.clone(), job.time, job.zoom);
        if !self.busy && self.asked.as_ref() != Some(&wanted) {
            self.busy = self.jobs.send(job).is_ok();
            self.asked = Some(wanted);
        }
        self.texture.as_ref()
    }
}
