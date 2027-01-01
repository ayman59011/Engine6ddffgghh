//! Subtitles from speech: the choices, the download of the model, and the work in the background.
use super::lang::{rtl, t};
use super::theme::*;
use super::widgets::*;
use super::{icons, lock, App, Kind, Tools};
use crate::speech::{self, Wish, LANGUAGES, MODELS, USUAL};
use eframe::egui::{self, vec2, Rect, Sense, Ui};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use studio_core::{Caption, Command};

#[derive(Default)]
struct Work {
    downloading: bool,
    progress: f32,
    done: Option<Result<Vec<Caption>, String>>,
}

struct Job {
    work: Arc<Mutex<Work>>,
    stop: Arc<AtomicBool>,
    /// The project and the page it was started for.
    of: PathBuf,
    page: u64,
}

#[derive(Default)]
pub struct State {
    pub open: bool,
    to_english: bool,
    whole: bool,
    job: Option<Job>,
}

impl App {
    /// The button in the text section, or the progress of the work.
    pub(super) fn speech_button(&mut self, ui: &mut Ui) {
        let width = ui.available_width();
        if let Some(job) = &self.speech.job {
            let (downloading, progress) = {
                let w = lock(&job.work);
                (w.downloading, w.progress)
            };
            let percent = (progress * 100.0) as u32;
            let text = match (downloading, rtl()) {
                (true, true) => format!("ينزّل نموذج الكلام {percent}%"),
                (true, false) => format!("Downloading the speech model {percent}%"),
                (false, true) => format!("يستمع ويكتب {percent}%"),
                (false, false) => format!("Listening and writing {percent}%"),
            };
            row(ui, 32.0, |ui| {
                let (rect, _) = ui.allocate_exact_size(vec2(width - 40.0, 32.0), Sense::hover());
                ui.painter().rect_filled(rect, RADIUS, RAISED);
                let part = vec2(rect.width() * progress.clamp(0.0, 1.0), rect.height());
                ui.painter().rect_filled(Rect::from_min_size(rect.min, part), RADIUS, ACCENT_SOFT);
                write(ui.painter(), rect, &text, 12.5, TEXT, Side::Center);
                if icon_button(ui, icons::CLOSE, false, Tip(t("إلغاء", "Cancel"), "", "")).clicked() {
                    job.stop.store(true, Ordering::Relaxed);
                }
            });
            return;
        }
        let about = Tip(
            t("ترجمة تلقائية", "Automatic subtitles"),
            t("يستمع إلى الكلام ويكتبه على الفيديو في وقته", "Listens to the speech and writes it on the video"),
            "",
        );
        let text = t("اكتب الكلام تلقائيًا", "Subtitles from speech");
        if button(ui, Some(icons::SUBTITLES), text, true, width, about).clicked() {
            self.speech.open = true;
            self.speech.whole = !self.current().is_some_and(|l| l.is_media());
        }
    }

    pub(super) fn speech_page(&mut self, ui: &mut Ui) {
        self.tools_notice(ui);
        hint(
            ui,
            t(
                "يعمل على جهازك دون إنترنت ودون حساب. لا يُرسل صوتك إلى أي مكان.",
                "Works on this computer, without internet or an account. Your sound is not sent anywhere.",
            ),
        );
        let clip = self.current().filter(|l| l.is_media()).map(|l| l.id);
        if clip.is_some() {
            label(ui, t("أي صوت؟", "Which sound?"), 13.0, WEAK);
            let sources = [(false, t("المقطع المحدد", "Selected clip")), (true, t("الفيديو كله", "Whole video"))];
            segmented(ui, &mut self.speech.whole, &sources);
        }
        let before = self.settings.clone();
        let auto = t("يتعرّف عليها", "Find out");
        if !LANGUAGES.iter().any(|l| l.0 == self.settings.speech_language) {
            self.settings.speech_language = if rtl() { "ar" } else { "auto" }.into();
        }
        let languages: Vec<(String, String)> =
            LANGUAGES.iter().map(|(c, n)| (c.to_string(), if *c == "auto" { auto } else { n }.to_string())).collect();
        choose(ui, t("لغة الكلام", "Spoken"), &mut self.settings.speech_language, &languages);
        if !MODELS.iter().any(|m| m.name == self.settings.speech_model) {
            self.settings.speech_model = speech::best().unwrap_or(&MODELS[USUAL]).name.into();
        }
        label(ui, t("الدقة", "Accuracy"), 13.0, WEAK);
        let names = [t("أسرع", "Faster"), t("متوازن", "Balanced"), t("أدق، أبطأ", "Best, slower")];
        let mut pick = MODELS.iter().position(|m| m.name == self.settings.speech_model).unwrap_or(USUAL);
        let levels: Vec<(usize, &str)> = names.into_iter().enumerate().collect();
        if segmented(ui, &mut pick, &levels) {
            self.settings.speech_model = MODELS[pick].name.into();
        }
        if self.settings != before {
            self.settings.save();
        }
        // The quicker of whisper's large models cannot translate.
        let able = pick + 1 < MODELS.len() && self.settings.speech_language != "en";
        ui.add_enabled_ui(able, |ui| {
            switch(ui, t("اكتبه مترجمًا إلى الإنجليزية", "Translate into English"), &mut self.speech.to_english)
        });
        let model = &MODELS[pick];
        let megabytes = model.bytes / 1_000_000;
        if model.ready() {
            hint(
                ui,
                t(
                    "قد يأخذ دقائق في الفيديو الطويل. يمكنك متابعة العمل.",
                    "A long video takes minutes. You can keep working.",
                ),
            );
        } else {
            let text = if rtl() {
                format!("أول مرة فقط: ينزّل نموذج الكلام ({megabytes} ميغابايت) من huggingface.co")
            } else {
                format!("Only the first time: downloads the speech model ({megabytes} MB) from huggingface.co")
            };
            hint(ui, &text);
        }
        ui.add_space(8.0);
        let ready = *lock(&self.tools) == Tools::Ready && self.speech.job.is_none();
        let width = ui.available_width();
        ui.add_enabled_ui(ready, |ui| {
            let about = Tip(
                t("ابدأ", "Start"),
                t("يضيف الأسطر في صف واحد، ويمكنك تعديل كل سطر", "Adds the lines on one row; each can be edited"),
                "",
            );
            let text = if model.ready() {
                t("ابدأ الكتابة", "Start")
            } else {
                t("نزّل وابدأ", "Download and start")
            };
            if button(ui, Some(icons::SUBTITLES), text, true, width, about).clicked() {
                let wish = Wish {
                    layer: clip.filter(|_| !self.speech.whole),
                    language: self.settings.speech_language.clone(),
                    to_english: able && self.speech.to_english,
                };
                self.listen(pick, wish, ui.ctx().clone());
                self.speech.open = false;
            }
        });
    }

    fn listen(&mut self, model: usize, wish: Wish, ctx: egui::Context) {
        let (work, stop) = (Arc::new(Mutex::new(Work::default())), Arc::new(AtomicBool::new(false)));
        self.speech.job =
            Some(Job { work: work.clone(), stop: stop.clone(), of: self.store.path.clone(), page: self.project.page });
        let (project, store) = (self.project.clone(), self.store.clone());
        std::thread::spawn(move || {
            let model = &MODELS[model];
            let show = {
                let work = work.clone();
                let ctx = ctx.clone();
                move |downloading, progress| {
                    let mut w = lock(&work);
                    (w.downloading, w.progress) = (downloading, progress);
                    ctx.request_repaint();
                }
            };
            let run = || {
                if !model.ready() {
                    model.download(&mut |p| {
                        show(true, p);
                        !stop.load(Ordering::Relaxed)
                    })?;
                }
                show(false, 0.0);
                let show = show.clone();
                speech::captions(model, &project, &store, &wish, &stop, move |p| show(false, p))
            };
            let result = run();
            lock(&work).done = Some(result);
            ctx.request_repaint();
        });
    }

    /// Puts finished subtitles on the timeline.
    pub(super) fn follow_speech(&mut self) {
        let Some(job) = &self.speech.job else { return };
        let Some(done) = lock(&job.work).done.take() else { return };
        let page = job.page;
        let same = job.of == self.store.path && self.project.page_ids().contains(&page);
        self.speech.job = None;
        match done {
            Ok(_) if !same => {
                self.note(t("تغيّر المشروع، فلم تُضف الترجمة", "The project changed, so no subtitles were added"))
            }
            Ok(captions) => {
                self.open_page(page);
                self.add_captions(captions)
            }
            Err(e) if e == "cancelled" => self.toast(Kind::Note, t("أُلغيت الترجمة", "Subtitles cancelled"), None),
            Err(e) => {
                crate::report::log(&e);
                self.fail(e);
            }
        }
    }

    pub(super) fn add_captions(&mut self, captions: Vec<Caption>) {
        let count = captions.len();
        if self.change(Command::AddCaptions { captions, size: None, color: None }).is_some() {
            let text = if rtl() {
                format!("أُضيفت {count} من أسطر الترجمة")
            } else {
                format!("Added {count} subtitles")
            };
            self.toast(Kind::Good, text, None);
        }
    }
}
