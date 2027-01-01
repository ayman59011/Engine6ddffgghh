//! Export, settings, shortcuts, and short messages.
use super::lang::{self, rtl, t};
use super::theme::*;
use super::widgets::*;
use super::{icons, lock, App, Kind, Tools};
use eframe::egui::{self, vec2, Align2, Id, Rect, Sense, Ui};
use std::path::Path;
use studio_render::{hardware_encoder, Options};

pub struct State {
    pub export: bool,
    pub settings: bool,
    pub keys: bool,
    format: &'static str,
    /// Shorter side of the picture, 0 for the project's own size.
    side: u32,
    fps: u32,
    quality: f32,
    hardware: bool,
}

impl Default for State {
    fn default() -> Self {
        Self {
            export: false,
            settings: false,
            keys: false,
            format: "mp4",
            side: 0,
            fps: 0,
            quality: 0.66,
            hardware: false,
        }
    }
}

impl State {
    pub fn is_open(&self) -> bool {
        self.export || self.settings || self.keys
    }
}

fn modal(ctx: &egui::Context, name: &str, width: f32, head: &str, add: impl FnOnce(&mut Ui)) -> bool {
    let frame =
        egui::Frame::new().fill(PANEL).corner_radius(14).inner_margin(18.0).stroke(egui::Stroke::new(1.0, LINE));
    let mut close = false;
    let shown = egui::Modal::new(Id::unique(name)).frame(frame).show(ctx, |ui| {
        ui.set_width(width);
        row(ui, 30.0, |ui| {
            let (rect, _) = ui.allocate_exact_size(vec2(width - 40.0, 28.0), Sense::hover());
            write(ui.painter(), rect, head, 18.0, TEXT, Side::Start);
            close = icon_button(ui, icons::CLOSE, false, Tip(t("إغلاق", "Close"), "", "Esc")).clicked();
        });
        ui.add_space(6.0);
        add(ui);
    });
    close || shown.should_close()
}

impl App {
    pub(super) fn dialogs(&mut self, ctx: &egui::Context) {
        if self.dialog.export && modal(ctx, "export", 440.0, t("تصدير", "Export"), |ui| self.export_page(ui)) {
            self.dialog.export = false;
        }
        if self.dialog.settings
            && modal(ctx, "settings", 440.0, t("الإعدادات", "Settings"), |ui| self.settings_page(ui))
        {
            self.dialog.settings = false;
        }
        if self.speech.open {
            let head = t("ترجمة تلقائية من الكلام", "Subtitles from speech");
            if modal(ctx, "speech", 440.0, head, |ui| self.speech_page(ui)) {
                self.speech.open = false;
            }
        }
        if self.dialog.keys && modal(ctx, "keys", 440.0, t("اختصارات لوحة المفاتيح", "Keyboard shortcuts"), keys_page)
        {
            self.dialog.keys = false;
        }
    }

    fn export_page(&mut self, ui: &mut Ui) {
        let ready = *lock(&self.tools) == Tools::Ready;
        self.tools_notice(ui);
        label(ui, t("النوع", "Format"), 13.0, WEAK);
        let formats = [("mp4", "MP4"), ("gif", "GIF"), ("png", t("صورة", "Picture")), ("mp3", "MP3"), ("wav", "WAV")];
        segmented(ui, &mut self.dialog.format, &formats);
        let format = self.dialog.format;
        let about = match format {
            "mp4" => t("فيديو مع الصوت، يعمل في كل المواقع والأجهزة", "Video with sound, works everywhere"),
            "gif" => t("صورة متحركة بلا صوت، للمقاطع القصيرة", "Moving picture without sound, for short clips"),
            "png" => t("الصورة الظاهرة الآن عند المؤشر", "The picture at the playhead"),
            _ => t("صوت المشروع وحده", "Only the sound of the project"),
        };
        hint(ui, about);
        let p = &self.project;
        let own = p.width.min(p.height);
        let picture = !matches!(format, "mp3" | "wav");
        if picture {
            let mut sides = vec![(0, format!("{} ({own}p)", t("مثل المشروع", "Same as project")))];
            for s in [360, 480, 720, 1080, 1440, 2160] {
                if s != own {
                    sides.push((s, if s == 2160 { "4K (2160p)".into() } else { format!("{s}p") }));
                }
            }
            choose(ui, t("الدقة", "Resolution"), &mut self.dialog.side, &sides);
        }
        let scale = if self.dialog.side == 0 { 1.0 } else { self.dialog.side as f32 / own as f32 };
        if matches!(format, "mp4" | "gif") {
            let mut rates = vec![(0, format!("{} ({})", t("مثل المشروع", "Same as project"), p.fps))];
            rates.extend([10, 15, 24, 30, 60].map(|f| (f, f.to_string())));
            choose(ui, t("إطار بالثانية", "Frames/s"), &mut self.dialog.fps, &rates);
        }
        if format == "mp4" {
            label(ui, t("الجودة", "Quality"), 13.0, WEAK);
            let levels =
                [(0.3, t("حجم صغير", "Small file")), (0.66, t("عالية", "High")), (1.0, t("أعلى جودة", "Best"))];
            segmented(ui, &mut self.dialog.quality, &levels);
            // Asked only once ffmpeg is known to be there, when the answer is ready.
            if ready && hardware_encoder().is_some() {
                let text = t("أسرع بكرت الشاشة", "Faster with the graphics card");
                switch(ui, text, &mut self.dialog.hardware);
            }
        }
        if picture {
            let (w, h) = ((p.width as f32 * scale).round(), (p.height as f32 * scale).round());
            let text = if format == "png" {
                format!("{w}×{h}")
            } else if rtl() {
                format!("الناتج {w}×{h}، مدته {:.1} ثانية", p.duration)
            } else {
                format!("Result: {w}×{h}, {:.1} s", p.duration)
            };
            hint(ui, &text);
        }
        ui.add_space(8.0);
        let free = self.export.is_none() && (ready || matches!(format, "gif" | "png"));
        let (width, name) = (ui.available_width(), self.project.name.clone());
        ui.add_enabled_ui(free, |ui| {
            let about = Tip(
                t("تصدير", "Export"),
                t(
                    "تختار مكان الحفظ، ويمكنك متابعة العمل أثناء التصدير",
                    "You choose where. You can keep working meanwhile",
                ),
                "",
            );
            let text = t("اختر المكان وصدّر", "Choose place and export");
            if button(ui, Some(icons::EXPORT), text, true, width, about).clicked() {
                let file =
                    rfd::FileDialog::new().add_filter(format, &[format]).set_file_name(format!("{name}.{format}"));
                if let Some(path) = file.save_file() {
                    self.flush();
                    let d = &self.dialog;
                    let options =
                        Options { scale, fps: d.fps, quality: d.quality, at: self.time, hardware: d.hardware };
                    self.export_to(path, options, ui.ctx().clone());
                    self.dialog.export = false;
                }
            }
        });
    }

    fn settings_page(&mut self, ui: &mut Ui) {
        label(ui, t("لغة التطبيق", "Language"), 13.0, WEAK);
        let mut english = self.settings.english;
        if segmented(ui, &mut english, &[(false, "العربية"), (true, "English")]) {
            self.set_language(english);
        }
        ui.add_space(8.0);
        self.claude_settings(ui);
        ui.add_space(8.0);
        label(ui, t("أدوات الفيديو", "Video tools"), 15.0, TEXT);
        if *lock(&self.tools) == Tools::Ready {
            hint(ui, t("ffmpeg مثبت ويعمل", "ffmpeg is installed and works"));
        }
        self.tools_notice(ui);
        ui.add_space(8.0);
        let version = env!("CARGO_PKG_VERSION");
        hint(ui, &format!("Motion Studio {version}"));
    }

    pub(super) fn set_language(&mut self, english: bool) {
        self.settings.english = english;
        self.settings.save();
        lang::set_english(english);
    }

    pub(super) fn show_toasts(&mut self, ctx: &egui::Context) {
        let life = |k: Kind, file: bool| match (k, file) {
            (_, true) => 15.0,
            (Kind::Bad, _) => 8.0,
            _ => 4.0,
        };
        self.toasts.retain(|t| t.since.elapsed().as_secs_f32() < life(t.kind, t.file.is_some()));
        let mut closed = None;
        for (i, toast) in self.toasts.iter().enumerate() {
            let (icon, shade) = match toast.kind {
                Kind::Good => (icons::CHECK, GOOD),
                Kind::Bad => (icons::WARN, BAD),
                Kind::Note => (icons::INFO, KEY),
            };
            let area = egui::Area::new(Id::unique(("toast", i)))
                .order(egui::Order::Tooltip)
                .anchor(Align2::CENTER_TOP, vec2(0.0, 62.0 + i as f32 * 46.0));
            area.show(ctx, |ui| {
                let words = galley(ctx, &toast.text, 13.5, TEXT, 460.0);
                let extra = if toast.file.is_some() { 134.0 } else { 0.0 };
                let size = vec2(words.size().x + 76.0 + extra, words.size().y.max(22.0) + 14.0);
                let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
                ui.painter().rect_filled(rect.translate(vec2(0.0, 3.0)), 10, egui::Color32::from_black_alpha(90));
                ui.painter().rect_filled(rect, 10, RAISED);
                ui.painter().rect_stroke(rect, 10, egui::Stroke::new(1.0, shade), egui::StrokeKind::Inside);
                let inner = rect.shrink2(vec2(10.0, 4.0));
                let layout = if rtl() {
                    egui::Layout::right_to_left(egui::Align::Center)
                } else {
                    egui::Layout::left_to_right(egui::Align::Center)
                };
                ui.scope_builder(egui::UiBuilder::new().max_rect(inner).layout(layout), |ui| {
                    let (mark, _) = ui.allocate_exact_size(vec2(20.0, 20.0), Sense::hover());
                    paint_icon(ui.painter(), mark.center(), icon, 17.0, shade);
                    let (text, _) = ui.allocate_exact_size(words.size(), Sense::hover());
                    place(ui.painter(), text, words, Side::Start, TEXT);
                    if let Some(file) = &toast.file {
                        let about = Tip(t("المجلد", "Folder"), t("يفتح مكان الملف", "Shows where the file is"), "");
                        let text = t("افتح المجلد", "Open folder");
                        if button(ui, Some(icons::OPEN), text, false, 124.0, about).clicked() {
                            show_in_folder(file);
                        }
                    }
                    if icon_sized(ui, icons::CLOSE, 22.0, false, Tip(t("إخفاء", "Hide"), "", "")).clicked() {
                        closed = Some(i);
                    }
                });
            });
        }
        if let Some(i) = closed {
            self.toasts.remove(i);
        }
    }
}

fn show_in_folder(file: &Path) {
    let result = if cfg!(windows) {
        // Explorer wants its option and the path as one argument.
        let mut option = std::ffi::OsString::from("/select,");
        option.push(file);
        std::process::Command::new("explorer").arg(option).spawn()
    } else {
        std::process::Command::new("xdg-open").arg(file.parent().unwrap_or(file)).spawn()
    };
    if let Err(e) = result {
        crate::report::log(&format!("open folder: {e}"));
    }
}

fn keys_page(ui: &mut Ui) {
    let list = [
        ("Space", t("تشغيل وإيقاف", "Play and pause")),
        ("S", t("قص المقطع عند المؤشر", "Cut at the playhead")),
        ("Delete", t("حذف المحدد", "Delete the selection")),
        ("Shift + Delete", t("حذف وسد الفراغ", "Delete and close the gap")),
        ("K", t("إضافة مفتاح حركة", "Add a keyframe")),
        ("← →", t("إطار للخلف أو للأمام", "One frame back or forward")),
        ("Shift + ← →", t("ثانية للخلف أو للأمام", "One second back or forward")),
        ("Home / End", t("بداية الفيديو ونهايته", "Start and end")),
        ("Ctrl + Z / Y", t("تراجع وإعادة", "Undo and redo")),
        ("Ctrl + C / X / V", t("نسخ وقص ولصق", "Copy, cut and paste")),
        ("Ctrl + D", t("تكرار المحدد", "Duplicate")),
        ("Ctrl + G", t("تجميع المحدد، ومع Shift فك المجموعة", "Group, and with Shift ungroup")),
        ("Ctrl + A", t("تحديد الكل", "Select all")),
        ("Ctrl + ⇕", t("تكبير الخط الزمني أو الصورة بعجلة الماوس", "Zoom the timeline or picture with the wheel")),
        (
            "Alt",
            t("مع النقر: عنصر واحد من مجموعته. أثناء السحب: بلا التصاق", "Click: one of a group. Dragging: no snapping"),
        ),
        ("Ctrl + E", t("تصدير", "Export")),
        ("Ctrl + N / O", t("مشروع جديد أو فتح مشروع", "New or open project")),
    ];
    egui::ScrollArea::vertical().max_height(460.0).show(ui, |ui| {
        for (keys, what) in list {
            let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 25.0), Sense::hover());
            write(ui.painter(), rect, what, 13.5, TEXT, Side::Start);
            let g = ui.painter().layout_no_wrap(keys.to_string(), egui::FontId::proportional(12.0), WEAK);
            let size = g.size() + vec2(14.0, 4.0);
            let x = if rtl() { rect.min.x } else { rect.max.x - size.x };
            let back = Rect::from_min_size(egui::pos2(x, rect.center().y - size.y / 2.0), size);
            ui.painter().rect_filled(back, 5, HOVER);
            ui.painter().galley(back.min + vec2(7.0, 2.0), g, WEAK);
        }
    });
}
