//! Long work on one clip in the background. It makes a new file, which then takes the clip's place.
use super::lang::{rtl, t};
use super::theme::*;
use super::widgets::*;
use super::{icons, lock, App, Kind};
use crate::edited::{self, Kind as Edit};
use eframe::egui::{self, vec2, Rect, Sense, Ui};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

#[derive(Default)]
struct Work {
    progress: f32,
    done: Option<Result<edited::Made, String>>,
}

pub struct Job {
    work: Arc<Mutex<Work>>,
    stop: Arc<AtomicBool>,
    id: u64,
    name: &'static str,
    /// The project it was started for.
    of: PathBuf,
}

impl App {
    pub(super) fn start_work(&mut self, id: u64, kind: Edit, name: &'static str, ctx: egui::Context) {
        if self.work.is_some() {
            return;
        }
        let (work, stop) = (Arc::new(Mutex::new(Work::default())), Arc::new(AtomicBool::new(false)));
        self.work = Some(Job { work: work.clone(), stop: stop.clone(), id, name, of: self.store.path.clone() });
        let (project, base) = (self.project.clone(), self.store.dir().to_path_buf());
        std::thread::spawn(move || {
            let result = edited::make(&project, &base, id, kind, &mut |p| {
                lock(&work).progress = p;
                ctx.request_repaint();
                !stop.load(Ordering::Relaxed)
            });
            lock(&work).done = Some(result);
            ctx.request_repaint();
        });
    }

    /// Progress with a way to stop, in the top bar.
    pub(super) fn work_progress(&mut self, ui: &mut Ui) {
        let Some(job) = &self.work else { return };
        if icon_button(ui, icons::CLOSE, false, Tip(t("إلغاء", "Cancel"), job.name, "")).clicked() {
            job.stop.store(true, Ordering::Relaxed);
        }
        let progress = lock(&job.work).progress.clamp(0.0, 1.0);
        let (rect, _) = ui.allocate_exact_size(vec2(170.0, 30.0), Sense::hover());
        ui.painter().rect_filled(rect, RADIUS, RAISED);
        let done = Rect::from_min_size(rect.min, vec2(rect.width() * progress, rect.height()));
        ui.painter().rect_filled(done, RADIUS, ACCENT_SOFT);
        let percent = (progress * 100.0) as u32;
        let text = if rtl() { format!("{} {percent}%", job.name) } else { format!("{}: {percent}%", job.name) };
        write(ui.painter(), rect, &text, 12.5, TEXT, Side::Center);
    }

    /// Puts a finished file in the clip's place.
    pub(super) fn follow_work(&mut self) {
        let Some(job) = &self.work else { return };
        let Some(done) = lock(&job.work).done.take() else { return };
        let (same, id) = (job.of == self.store.path, job.id);
        self.work = None;
        let command = match done {
            Err(e) if e == "cancelled" => return self.toast(Kind::Note, t("أُلغي العمل", "Cancelled"), None),
            Err(e) => {
                crate::report::log(&e);
                return self.fail(e);
            }
            Ok(made) => self.project.layer(id).filter(|_| same).and_then(|l| made.replace(l, self.store.dir())),
        };
        let Some(command) = command else {
            return self.note(t(
                "تغيّر المقطع أثناء العمل، فبقي كما هو",
                "The clip changed meanwhile, so it was left as it is",
            ));
        };
        let before = self.project.clone();
        self.change(command);
        if self.project != before {
            self.toast(
                Kind::Good,
                t("تم. الملف الأصلي باقٍ، ويمكنك التراجع", "Done. The original file is kept, and you can undo"),
                None,
            );
        }
    }
}
