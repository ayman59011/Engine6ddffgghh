//! File, undo, the project's name, and export.
use super::lang::{rtl, t};
use super::theme::*;
use super::widgets::*;
use super::{icons, lock, App, Job, Kind};
use crate::pack;
use eframe::egui::{self, pos2, vec2, Id, Rect, Sense, Ui};
use studio_core::Command;

impl App {
    /// Tells of a newer version, until it is closed.
    pub(super) fn news_bar(&mut self, ui: &mut Ui) {
        let news = lock(&self.news).clone();
        let Some(news) = news.filter(|n| n.version != self.settings.old_news && !self.settings.no_news) else { return };
        let frame = egui::Frame::new().fill(ACCENT_SOFT).inner_margin(egui::Margin::symmetric(12, 5));
        let mut close = false;
        egui::Panel::top("news").exact_size(40.0).frame(frame).show(ui, |ui| {
            row(ui, 30.0, |ui| {
                let head = if rtl() {
                    format!("نسخة جديدة {}", news.version)
                } else {
                    format!("New version {}", news.version)
                };
                let (mark, _) = ui.allocate_exact_size(vec2(22.0, 30.0), Sense::hover());
                paint_icon(ui.painter(), mark.center(), icons::DOWNLOAD, 16.0, ACCENT);
                let notes = news.notes(!rtl());
                let about = Tip(
                    t("صفحة التنزيل", "Download page"),
                    t(
                        "تفتح في المتصفح. نزّل المثبّت وشغّله، وتبقى مشاريعك كما هي",
                        "Opens in the browser. Download the installer and run it; your projects stay as they are",
                    ),
                    "",
                );
                let words = (ui.available_width() - 200.0).max(60.0);
                let (rect, response) = ui.allocate_exact_size(vec2(words, 30.0), Sense::hover());
                let line = format!("{head}  ·  {}", notes.lines().next().unwrap_or_default());
                write(&ui.painter().with_clip_rect(rect), rect, &line, 13.5, TEXT, Side::Start);
                response.on_hover_ui(|ui| {
                    ui.set_max_width(340.0);
                    for l in notes.lines() {
                        label(ui, l, 12.5, TEXT);
                    }
                });
                if button(ui, None, t("صفحة التنزيل", "Download page"), true, 130.0, about).clicked() {
                    ui.ctx().open_url(egui::OpenUrl::new_tab(&news.page));
                }
                let about =
                    Tip(t("إخفاء", "Hide"), t("لا يظهر ثانية لهذه النسخة", "Not shown again for this version"), "");
                close = icon_button(ui, icons::CLOSE, false, about).clicked();
            });
        });
        if close {
            self.settings.old_news = news.version;
            self.settings.save();
        }
    }

    pub(super) fn topbar(&mut self, ui: &mut Ui) {
        let full = ui.max_rect();
        row(ui, 38.0, |ui| {
            let (rect, home) = ui.allocate_exact_size(vec2(34.0, 34.0), Sense::click());
            logo(ui.painter(), rect.shrink(2.0));
            let about = Tip(
                t("الصفحة الرئيسية", "Home"),
                t("مشروع جديد أو فتح مشروع سابق", "Start a project or open an earlier one"),
                "Ctrl+N",
            );
            if tip(home, about).clicked() {
                self.flush();
                self.playing = false;
                self.start = true;
            }
            separator(ui);
            let open = Tip(t("فتح", "Open"), t("يفتح ملف مشروع محفوظ", "Opens a saved project file"), "Ctrl+O");
            if icon_button(ui, icons::OPEN, false, open).clicked() {
                self.open_dialog(ui.ctx());
            }
            let save = Tip(
                t("حفظ نسخة", "Save a copy"),
                t(
                    "مشروعك يُحفظ تلقائيًا. هذا الزر يحفظ نسخة منه في مكان تختاره",
                    "Your project saves itself. This keeps a copy where you choose",
                ),
                "",
            );
            if icon_button(ui, icons::SAVE, false, save).clicked() {
                self.save_copy();
            }
            let whole = Tip(
                t("المشروع كله في ملف واحد", "Whole project in one file"),
                t(
                    "يجمع المشروع وصوره ومقاطعه وخطوطه في ملف واحد، لتنقله إلى جهاز آخر أو تحتفظ به",
                    "Gathers the project, its pictures, clips and fonts in one file, to move or keep",
                ),
                "",
            );
            let free = self.export.is_none();
            if ui.add_enabled_ui(free, |ui| icon_button(ui, icons::PACKAGE, false, whole).clicked()).inner {
                self.save_whole(ui.ctx());
            }
            separator(ui);
            let undo = Tip(t("تراجع", "Undo"), t("يلغي آخر تغيير", "Takes back the last change"), "Ctrl+Z");
            if icon_button(ui, icons::UNDO, false, undo).clicked() {
                self.travel(false);
            }
            let redo = Tip(t("إعادة", "Redo"), t("يعيد ما تراجعت عنه", "Brings back what you undid"), "Ctrl+Y");
            if icon_button(ui, icons::REDO, false, redo).clicked() {
                self.travel(true);
            }
        });

        // The name stays in the middle whatever is beside it.
        let middle = Rect::from_center_size(full.center(), vec2(260.0, 34.0));
        ui.scope_builder(egui::UiBuilder::new().max_rect(middle), |ui| {
            let mut name = self.project.name.clone();
            let options =
                super::edit::Options {
                    hint: t("اسم المشروع", "Project name"), size: 13.5, ..Default::default()
                };
            if self.fields.show(ui, Id::unique("project name"), &mut name, options).changed {
                self.change(Command::SetCanvas {
                    name: Some(name),
                    width: None,
                    height: None,
                    fps: None,
                    duration: None,
                    background: None,
                });
            }
        });
        let saved = self.draft.is_empty();
        let x = if rtl() { middle.min.x - 52.0 } else { middle.max.x + 52.0 };
        let at = Rect::from_center_size(pos2(x, middle.center().y), vec2(84.0, 20.0));
        let words = if saved { t("محفوظ", "Saved") } else { t("يحفظ…", "Saving…") };
        write(ui.painter(), at, words, 12.0, if saved { GOOD } else { WEAK }, Side::Center);

        // The far side.
        let layout = if rtl() {
            egui::Layout::left_to_right(egui::Align::Center)
        } else {
            egui::Layout::right_to_left(egui::Align::Center)
        };
        let end = if rtl() {
            Rect::from_min_max(full.min, pos2(at.min.x - 8.0, full.max.y))
        } else {
            Rect::from_min_max(pos2(at.max.x + 8.0, full.min.y), full.max)
        };
        ui.scope_builder(egui::UiBuilder::new().max_rect(end).layout(layout), |ui| {
            self.export_button(ui);
            self.work_progress(ui);
            separator(ui);
            let settings = Tip(
                t("الإعدادات", "Settings"),
                t("اللغة وربط Claude وأدوات الفيديو", "Language, Claude and video tools"),
                "",
            );
            if icon_button(ui, icons::SETTINGS, false, settings).clicked() {
                self.dialog.settings = true;
            }
            let keys =
                Tip(t("الاختصارات", "Shortcuts"), t("كل اختصارات لوحة المفاتيح", "Every keyboard shortcut"), "F1");
            if icon_button(ui, icons::KEYBOARD, false, keys).clicked() {
                self.dialog.keys = true;
            }
        });
    }

    fn export_button(&mut self, ui: &mut Ui) {
        if self.export.is_none() {
            let about = Tip(
                t("تصدير", "Export"),
                t("يحفظ الفيديو أو الصورة لتنشرها", "Makes a video or picture to share"),
                "Ctrl+E",
            );
            if button(ui, Some(icons::EXPORT), t("تصدير", "Export"), true, 0.0, about).clicked() {
                self.dialog.export = true;
            }
            return;
        }
        self.export_progress(ui);
    }

    /// How far the export is, with a way to stop it; and what came of it.
    pub(super) fn export_progress(&mut self, ui: &mut Ui) {
        let Some(state) = self.export.clone() else { return };
        let mut s = lock(&state);
        let job = s.job;
        if let Some(done) = s.done.take() {
            drop(s);
            self.export = None;
            match done {
                Ok((file, _)) if job == Job::Unpack => {
                    self.open(file);
                    self.start = false;
                    let text = t(
                        "فُتح المشروع وصار محفوظًا على جهازك. تجده لاحقًا في المشاريع السابقة",
                        "The project is open and now kept on your computer. Find it later under earlier projects",
                    );
                    self.toast(Kind::Good, text, None);
                }
                Ok((file, _)) if job == Job::Pack => self.toast(
                    Kind::Good,
                    t("حُفظ المشروع كله في ملف واحد", "The whole project is in one file"),
                    Some(file),
                ),
                Ok((file, count)) => {
                    let name = file.file_name().unwrap_or_default().to_string_lossy().into_owned();
                    let text = match (count, rtl()) {
                        (1, true) => format!("اكتمل التصدير: {name}"),
                        (1, false) => format!("Exported {name}"),
                        (_, true) => format!("اكتمل التصدير. عدد الملفات: {count}"),
                        (_, false) => format!("Exported {count} files"),
                    };
                    self.toast(Kind::Good, text, Some(file));
                }
                Err(e) if e == "cancelled" => self.note(t("أُلغي العمل", "Cancelled")),
                Err(e) => self.fail(e),
            }
            return;
        }
        let stop = Tip(t("إلغاء", "Cancel"), "", "");
        if icon_button(ui, icons::CLOSE, false, stop).clicked() {
            s.cancel = true;
        }
        let (rect, _) = ui.allocate_exact_size(vec2(150.0, 30.0), Sense::hover());
        ui.painter().rect_filled(rect, RADIUS, RAISED);
        let done = Rect::from_min_size(rect.min, vec2(rect.width() * s.progress, rect.height()));
        ui.painter().rect_filled(done, RADIUS, ACCENT_SOFT);
        let percent = (s.progress * 100.0) as u32;
        let word = match job {
            Job::Export => t("يصدّر", "Exporting"),
            Job::Pack => t("يحفظ", "Saving"),
            Job::Unpack => t("يفتح", "Opening"),
        };
        let text = format!("{word} {percent}%");
        write(ui.painter(), rect, &text, 12.5, TEXT, Side::Center);
    }

    /// Asks first if some of its files are gone.
    fn save_whole(&mut self, ctx: &egui::Context) {
        self.flush();
        self.dialog.missing = pack::missing(&self.project, self.store.dir());
        if self.dialog.missing.is_empty() {
            self.choose_whole(ctx);
        }
    }

    pub(super) fn choose_whole(&mut self, ctx: &egui::Context) {
        let name = format!("{}.{}", self.project.name, pack::KIND);
        let dialog = rfd::FileDialog::new().add_filter("Motion Studio", &[pack::KIND]).set_file_name(name);
        if let Some(path) = dialog.save_file() {
            self.pack(path, ctx.clone());
        }
    }

    fn save_copy(&mut self) {
        self.flush();
        let name = format!("{}.json", self.project.name);
        let dialog = rfd::FileDialog::new().add_filter("Motion Studio", &["json"]).set_file_name(name);
        let Some(path) = dialog.save_file() else { return };
        // Media beside the project is named relative to it, which would break in another folder.
        let data = serde_json::to_vec_pretty(&self.project.with_whole_paths(self.store.dir())).unwrap_or_default();
        match std::fs::write(&path, data) {
            Ok(()) => self.toast(Kind::Good, t("حُفظت النسخة", "Copy saved"), Some(path)),
            Err(e) => self.fail(e.to_string()),
        }
    }
}

pub fn logo(painter: &egui::Painter, rect: Rect) {
    painter.rect_filled(rect, (rect.width() * 0.26) as u8, ACCENT);
    let p = |x: f32, y: f32| rect.min + rect.size() * vec2(x, y);
    let dark = egui::Color32::from_rgb(28, 13, 10);
    let stroke = egui::Stroke::new(rect.width() * 0.06, dark);
    painter.add(egui::Shape::convex_polygon(vec![p(0.36, 0.28), p(0.36, 0.72), p(0.74, 0.5)], dark, stroke));
}
