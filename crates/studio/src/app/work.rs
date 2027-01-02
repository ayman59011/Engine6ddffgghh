//! Long work on one clip in the background. It makes a new file, which then takes the clip's place,
//! or finds the path of something in it.
use super::lang::{rtl, t};
use super::theme::*;
use super::widgets::*;
use super::{icons, lock, App, Kind};
use crate::edited::{self, Kind as Edit};
use crate::{bring, follow, layers, own, shelf, voice};
use eframe::egui::{self, vec2, Rect, Sense, Ui};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use studio_core::{pages, Command, Project};

enum Done {
    File(edited::Made),
    Path(follow::Found),
    /// Speech, the second it goes to, and whether its words are shown.
    Said(voice::Spoken, f32, bool),
    /// Pages of a PDF.
    Pages(bring::Brought),
    Layers(layers::Brought),
    /// A template of the user was kept.
    Kept,
    Own(own::Ready),
    /// A sound, its key, and where it goes; None only to hear it.
    Sound(shelf::Ready, String, Option<(u64, f32)>),
}

#[derive(Default)]
struct Work {
    progress: f32,
    done: Option<Result<Done, String>>,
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
        self.work_on(id, name, ctx, move |p, base, tell| edited::make(p, base, id, kind, tell).map(Done::File));
    }

    pub(super) fn start_following(&mut self, ask: follow::Ask, ctx: egui::Context) {
        let name = t("يتتبّع العنصر", "Following");
        self.work_on(ask.video, name, ctx, move |p, base, tell| follow::find(p, base, ask, tell).map(Done::Path));
    }

    pub(super) fn start_reading(&mut self, wish: voice::Wish, subtitles: bool, ctx: egui::Context) {
        let name = if voice::to_download(&wish.voice) > 0 {
            t("ينزّل الصوت ثم ينطق", "Fetching the voice")
        } else {
            t("ينطق النص", "Reading aloud")
        };
        let at = self.time;
        self.work_on(0, name, ctx, move |p, base, tell| {
            voice::speak(p, base, &wish, tell).map(|s| Done::Said(s, at, subtitles))
        });
    }

    pub(super) fn start_bringing(&mut self, file: PathBuf, pages: std::ops::Range<usize>, ctx: egui::Context) {
        let name = t("يجهّز صفحات PDF", "Reading the PDF");
        self.work_on(0, name, ctx, move |p, base, tell| bring::pages(p, base, &file, pages, tell).map(Done::Pages));
    }

    pub(super) fn start_layers(&mut self, file: PathBuf, wish: layers::Wish, ctx: egui::Context) {
        let name = t("يفتح طبقات الملف", "Opening the layers");
        self.work_on(0, name, ctx, move |p, base, tell| layers::open(p, base, &file, wish, tell).map(Done::Layers));
    }

    pub(super) fn keep_template(&mut self, name: String, ctx: egui::Context) {
        self.flush();
        let about = t("يحفظ القالب", "Saving the template");
        self.work_on(0, about, ctx, move |p, base, tell| own::save(p, base, &name, tell).map(|_| Done::Kept));
    }

    pub(super) fn add_own(&mut self, file: PathBuf, ctx: egui::Context) {
        let about = t("يضيف القالب", "Adding the template");
        self.work_on(0, about, ctx, move |_, base, tell| own::ready(&file, base, tell).map(Done::Own));
    }

    /// Gets a sound to hear it, or to add it at the playhead.
    pub(super) fn get_sound(&mut self, sound: shelf::Sound, add: bool, ctx: egui::Context) {
        let name = match sound {
            shelf::Sound::Song(id) if !shelf::here(id) => t("ينزّل المقطوعة", "Fetching the music"),
            _ => t("يجهّز الصوت", "Making the sound"),
        };
        if self.work.is_some() {
            return self.note(t("انتظر حتى ينتهي العمل الجاري", "Wait for the work in progress"));
        }
        let to = add.then_some((self.project.page, self.time));
        self.work_on(0, name, ctx, move |_, _, tell| {
            shelf::ready(&sound, tell).map(|r| Done::Sound(r, sound.key(), to))
        });
    }

    fn work_on(
        &mut self,
        id: u64,
        name: &'static str,
        ctx: egui::Context,
        make: impl FnOnce(&Project, &Path, &mut dyn FnMut(f32) -> bool) -> Result<Done, String> + Send + 'static,
    ) {
        if self.work.is_some() {
            return;
        }
        let (work, stop) = (Arc::new(Mutex::new(Work::default())), Arc::new(AtomicBool::new(false)));
        self.work = Some(Job { work: work.clone(), stop: stop.clone(), id, name, of: self.store.path.clone() });
        let (project, base) = (self.project.clone(), self.store.dir().to_path_buf());
        std::thread::spawn(move || {
            let result = make(&project, &base, &mut |p| {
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
        // The user may have gone to another page meanwhile.
        let there = self.project.page_of(id).and_then(|page| self.project.with_page(page)).filter(|_| same);
        let command = match done {
            Err(e) if e == "cancelled" => return self.toast(Kind::Note, t("أُلغي العمل", "Cancelled"), None),
            Err(e) => {
                crate::report::log(&e);
                return self.fail(e);
            }
            Ok(Done::Said(spoken, at, subtitles)) => return self.put_speech(&spoken, at, subtitles, same),
            Ok(Done::Kept) => {
                return self.toast(Kind::Good, t("حُفظ في «قوالبي»", "Kept under My templates"), None);
            }
            Ok(Done::Own(ready)) => {
                let text = t("أُضيف القالب في صفحة جديدة", "The template was added as a new page");
                return self.put_new_pages(text, same, |p, _| ready.commands(p));
            }
            Ok(Done::Layers(brought)) => {
                let (slot, lost, count) = (self.slot(), brought.lost, brought.count());
                let mut text = if rtl() { format!("الطبقات: {count}. ") } else { format!("Layers: {count}. ") };
                let notes = [
                    (
                        brought.flat as usize,
                        t(
                            "لم أستطع قراءة الطبقات، ففتحته كصورة واحدة",
                            "The layers could not be read, so it is one picture",
                        ),
                    ),
                    (lost.texts, t("نصوص صارت صورًا", "texts became pictures")),
                    (lost.styles, t("طبقات فقدت ظلالها أو توهجها", "layers lost their shadows or glows")),
                    (lost.changes, t("طبقات لتعديل الألوان تُركت", "colour changing layers were left out")),
                    (lost.blends, t("طبقات تغيّرت طريقة مزجها", "layers mix in another way")),
                ];
                for (i, (n, what)) in notes.into_iter().enumerate().filter(|(_, n)| n.0 > 0) {
                    text += &if i == 0 { format!("{what}. ") } else { format!("{n} {what}. ") };
                }
                return self.put_new_pages(text.trim(), same, |p, base| brought.commands(p, base, slot));
            }
            Ok(Done::Pages(brought)) => {
                let text = t("أُضيفت الصفحات. اكتب وارسم فوقها", "The pages were added. Write and draw over them");
                return self.put_new_pages(text, same, |p, base| brought.commands(p, base));
            }
            Ok(Done::Sound(ready, key, None)) => return self.hear(&ready, key),
            Ok(Done::Sound(ready, _, Some((page, at)))) => return self.put_sound(&ready, page, at, same),
            Ok(Done::Path(found)) => return self.go_along(&found, id, there),
            Ok(Done::File(made)) => there.and_then(|p| p.layer(id).and_then(|l| made.replace(l, self.store.dir()))),
        };
        let Some(command) = command else {
            return self.note(t(
                "تغيّر المقطع أثناء العمل، فبقي كما هو",
                "The clip changed meanwhile, so it was left as it is",
            ));
        };
        let before = self.project.clone();
        self.change_all(pages::on_page_of(&before, id, vec![command]));
        if self.project != before {
            self.toast(
                Kind::Good,
                t("تم. الملف الأصلي باقٍ، ويمكنك التراجع", "Done. The original file is kept, and you can undo"),
                None,
            );
        }
    }

    fn put_speech(&mut self, spoken: &voice::Spoken, at: f32, subtitles: bool, same: bool) {
        if !same || !self.project.page_ids().contains(&spoken.page) {
            return self.note(t("تغيّر المشروع، فلم يُضف الصوت", "The project changed, so the speech was not added"));
        }
        self.open_page(spoken.page);
        let commands = spoken.commands(&self.project, self.store.dir(), at, subtitles);
        if self.change_all(commands).is_some() {
            self.flush();
            let text = t("أُضيف التعليق الصوتي عند المؤشر", "The speech was added at the playhead");
            self.toast(Kind::Good, text, None);
        }
    }

    fn put_sound(&mut self, ready: &shelf::Ready, page: u64, at: f32, same: bool) {
        if !same || !self.project.page_ids().contains(&page) {
            return self.note(t("تغيّر المشروع، فلم يُضف الصوت", "The project changed, so the sound was not added"));
        }
        self.open_page(page);
        match ready.commands(&self.project, self.store.dir(), at) {
            Ok(commands) => {
                if self.change_all(commands).is_some() {
                    self.flush();
                    self.toast(Kind::Good, t("أُضيف الصوت عند المؤشر", "The sound was added at the playhead"), None);
                }
            }
            Err(e) => self.fail(e),
        }
    }

    fn put_new_pages(&mut self, text: &str, same: bool, make: impl FnOnce(&Project, &Path) -> Vec<Command>) {
        if !same {
            return self.note(t("تغيّر المشروع، فلم تُضف الصفحات", "The project changed, so the pages were not added"));
        }
        self.flush();
        let commands = make(&self.project, self.store.dir());
        if self.change_all(commands).is_some() {
            self.flush();
            self.selected.clear();
            self.seek(0.0);
            self.toast(Kind::Good, text, None);
        }
    }

    fn go_along(&mut self, found: &follow::Found, id: u64, there: Option<Project>) {
        let Some(commands) = there.and_then(|p| found.commands(&p)) else {
            return self.note(t(
                "لم أتمكن من تتبعه هنا. حدّد العنصر في لحظة أوضح أو بمربع أقرب إلى حدوده",
                "It could not be followed here. Mark it at a clearer moment, or with a closer box",
            ));
        };
        self.change_all(pages::on_page_of(&self.project, id, commands));
        self.flush();
        let (from, to, lost) = found.seen(self.project.fps);
        if !lost {
            return self.toast(Kind::Good, t("تم التتبع في المقطع كله", "Followed through the whole clip"), None);
        }
        // Said rather than guessed.
        let text = if rtl() {
            format!("تُبع من الثانية {from:.1} إلى {to:.1}. خارج ذلك لم يعد العنصر ظاهرًا بوضوح")
        } else {
            format!("Followed from {from:.1} to {to:.1} s. It is not clearly seen outside that")
        };
        self.toast(Kind::Note, text, None);
    }
}
