//! Export, settings, shortcuts, and short messages.
use super::lang::{self, rtl, t};
use super::theme::*;
use super::widgets::*;
use super::{catalog, icons, lock, App, Kind, Tools};
use crate::graphics;
use eframe::egui::{self, vec2, Align2, Id, Rect, Sense, Ui};
use std::path::Path;
use std::time::Duration;
use studio_render::{film_length, hardware_encoder, Film, Options, Turn};

pub struct State {
    pub export: bool,
    pub settings: bool,
    pub keys: bool,
    /// Files that are gone, before the whole project is saved in one file.
    pub missing: Vec<String>,
    format: &'static str,
    /// Shorter side of the picture, 0 for the project's own size.
    side: u32,
    fps: u32,
    quality: f32,
    hardware: bool,
    /// Several picture sizes at once, which ones, and whether pictures fill them.
    several: bool,
    sizes: [bool; 5],
    fill: bool,
    /// Every page, as a picture each. Pages left out, and whether they are for paper.
    every: bool,
    pub pages_off: Vec<u64>,
    print: bool,
    /// Every page in one video, and how.
    film: bool,
    turn: Turn,
    still: f32,
}

impl Default for State {
    fn default() -> Self {
        Self {
            export: false,
            settings: false,
            keys: false,
            missing: Vec::new(),
            format: "mp4",
            side: 0,
            fps: 0,
            quality: 0.66,
            hardware: false,
            several: false,
            sizes: [true, true, true, false, false],
            fill: true,
            every: true,
            pages_off: Vec::new(),
            print: true,
            film: false,
            turn: Turn::Fade,
            still: 5.0,
        }
    }
}

impl State {
    fn as_film(&self) -> Film {
        Film { turn: self.turn, still: Some(self.still) }
    }

    /// Begins with the format that suits a project.
    pub fn suit(&mut self, design: bool) {
        self.format = if design { "pdf" } else { "mp4" };
        self.film = design;
        self.pages_off.clear();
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
        if self.sheet.is_some() && modal(ctx, "sheet", 620.0, t("البيانات", "Data"), |ui| self.sheet_page(ui)) {
            self.sheet = None;
        }
        if self.psd.is_some()
            && modal(ctx, "psd", 440.0, t("ملف فوتوشوب", "Photoshop file"), |ui| self.psd_page(ui))
        {
            self.psd = None;
        }
        if self.sheets.is_some() {
            let head = t("إضافة ملف PDF", "Add a PDF");
            if modal(ctx, "sheets", 440.0, head, |ui| self.sheets_page(ui)) {
                self.sheets = None;
            }
        }
        if self.narration.open {
            let head = t("تعليق صوتي من نص", "Speech from text");
            if modal(ctx, "narration", 460.0, head, |ui| self.narration_page(ui)) {
                self.narration.open = false;
            }
        }
        if self.dialog.keys && modal(ctx, "keys", 440.0, t("اختصارات لوحة المفاتيح", "Keyboard shortcuts"), keys_page)
        {
            self.dialog.keys = false;
        }
        if !self.dialog.missing.is_empty() {
            let head = t("ملفات غير موجودة", "Missing files");
            if modal(ctx, "missing", 440.0, head, |ui| self.missing_page(ui)) {
                self.dialog.missing.clear();
            }
        }
    }

    fn missing_page(&mut self, ui: &mut Ui) {
        let about = t(
            "هذه الملفات نُقلت أو حُذفت من مكانها، فلن تكون في الملف الواحد:",
            "These files were moved or deleted, so they will not be in the one file:",
        );
        hint(ui, about);
        let shown = 8;
        for name in self.dialog.missing.iter().take(shown) {
            label(ui, name, 13.5, TEXT);
        }
        let more = self.dialog.missing.len().saturating_sub(shown);
        if more > 0 {
            hint(ui, &if rtl() { format!("وعدد آخر: {more}") } else { format!("and {more} more") });
        }
        ui.add_space(8.0);
        let text = t("احفظ بدونها", "Save without them");
        let about = Tip(text, t("بقية المشروع تُحفظ كما هي", "The rest of the project is saved as it is"), "");
        let width = ui.available_width();
        if button(ui, Some(icons::PACKAGE), text, true, width, about).clicked() {
            self.dialog.missing.clear();
            self.choose_whole(ui.ctx());
        }
    }

    fn export_page(&mut self, ui: &mut Ui) {
        let ready = *lock(&self.tools) == Tools::Ready;
        self.tools_notice(ui);
        label(ui, t("النوع", "Format"), 13.0, WEAK);
        let formats = [
            ("mp4", "MP4"),
            ("gif", "GIF"),
            ("png", t("صورة", "Picture")),
            ("pdf", "PDF"),
            ("mp3", "MP3"),
            ("wav", "WAV"),
        ];
        segmented(ui, &mut self.dialog.format, &formats);
        let format = self.dialog.format;
        let (many, picture) = (!self.project.pages.is_empty(), !matches!(format, "mp3" | "wav"));
        let about = match format {
            "mp4" => t("فيديو مع الصوت، يعمل في كل المواقع والأجهزة", "Video with sound, works everywhere"),
            "gif" => t("صورة متحركة بلا صوت، للمقاطع القصيرة", "Moving picture without sound, for short clips"),
            "png" if many && self.dialog.every => {
                t("صورة لكل صفحة، في اللحظة التي تكتمل فيها عناصرها", "A picture of each page, when all of it is there")
            }
            "png" => t("الصورة الظاهرة الآن عند المؤشر", "The picture at the playhead"),
            "pdf" => t(
                "يُحفظ كما يظهر تمامًا، ويمكن تحديد كلامه ونسخه. ألوانه RGB، وتحوّلها المطبعة إن احتاجت",
                "Looks exactly as it does here, and its words can be marked and copied. Colours are RGB",
            ),
            _ => t("صوت المشروع وحده", "Only the sound of the project"),
        };
        hint(ui, about);
        let film = many && format == "mp4" && self.film_choice(ui);
        if many && format == "gif" {
            hint(ui, t("الصفحة المفتوحة فقط", "Only the open page"));
        }
        if format == "png" && many {
            switch(ui, t("كل الصفحات", "All pages"), &mut self.dialog.every);
        }
        if format == "pdf" || (format == "png" && many && self.dialog.every) {
            return self.export_sheets(ui, format);
        }
        if format == "mp4" && !film {
            switch(ui, t("عدة مقاسات معًا", "Several sizes at once"), &mut self.dialog.several);
        }
        let several = format == "mp4" && self.dialog.several && !film;
        if several {
            self.size_cards(ui);
        }
        // All pages come in the size of the first.
        let front =
            if film { self.project.page_ids().first().and_then(|id| self.project.with_page(*id)) } else { None };
        let p = front.as_ref().unwrap_or(&self.project);
        let own = p.width.min(p.height);
        if picture && !several {
            let mut sides = vec![(0, format!("{} ({own}p)", t("مثل المشروع", "Same as project")))];
            for s in [360, 480, 720, 1080, 1440, 2160] {
                if s != own {
                    sides.push((s, if s == 2160 { "4K (2160p)".into() } else { format!("{s}p") }));
                }
            }
            choose(ui, t("الدقة", "Resolution"), &mut self.dialog.side, &sides);
        }
        let scale = if self.dialog.side == 0 || several { 1.0 } else { self.dialog.side as f32 / own as f32 };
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
        if picture && !several {
            let (w, h) = ((p.width as f32 * scale).round(), (p.height as f32 * scale).round());
            let seconds = if film { film_length(p, self.dialog.as_film()) } else { p.duration };
            let text = if format == "png" {
                format!("{w}×{h}")
            } else if rtl() {
                format!("الناتج {w}×{h}، مدته {seconds:.1} ثانية")
            } else {
                format!("Result: {w}×{h}, {seconds:.1} s")
            };
            hint(ui, &text);
        }
        ui.add_space(8.0);
        let chosen: Vec<(u32, u32)> =
            catalog::sizes().iter().zip(self.dialog.sizes).filter(|s| s.1).map(|(s, _)| (s.0, s.1)).collect();
        let free =
            self.export.is_none() && (ready || matches!(format, "gif" | "png")) && (!several || !chosen.is_empty());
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
            let text = match several {
                true if rtl() => format!("اختر المجلد وصدّر ({})", chosen.len()),
                true => format!("Choose folder and export ({})", chosen.len()),
                false => t("اختر المكان وصدّر", "Choose place and export").to_string(),
            };
            if button(ui, Some(icons::EXPORT), &text, true, width, about).clicked() {
                let d = &self.dialog;
                let options = Options { scale, fps: d.fps, quality: d.quality, at: self.time, hardware: d.hardware };
                if several {
                    if let Some(folder) = rfd::FileDialog::new().pick_folder() {
                        self.flush();
                        self.export_sizes(&folder, &chosen, self.dialog.fill, options, ui.ctx().clone());
                        self.dialog.export = false;
                    }
                    return;
                }
                let file =
                    rfd::FileDialog::new().add_filter(format, &[format]).set_file_name(format!("{name}.{format}"));
                if let Some(path) = file.save_file() {
                    self.flush();
                    let how = film.then(|| self.dialog.as_film());
                    self.export_to(path, options, how, ui.ctx().clone());
                    self.dialog.export = false;
                }
            }
        });
    }

    fn psd_page(&mut self, ui: &mut Ui) {
        let Some((file, wish)) = &mut self.psd else { return };
        label(ui, &file.file_name().unwrap_or_default().to_string_lossy(), 14.0, TEXT);
        ui.add_space(4.0);
        segmented(
            ui,
            &mut wish.whole,
            &[(false, t("كل طبقة وحدها", "Each layer")), (true, t("صورة واحدة", "One picture"))],
        );
        segmented(
            ui,
            &mut wish.here,
            &[(false, t("صفحة جديدة بمقاسه", "A page of its size")), (true, t("فوق صفحتي", "Over my page"))],
        );
        // Each choice has its words, so that the window stays as it is under the mouse.
        let about = if wish.whole {
            t(
                "كما يظهر في فوتوشوب بكل ظلاله وألوانه، لكن دون طبقات: تحرّكه وتقصّه قطعة واحدة",
                "As it looks in Photoshop, with all its shadows and colours, but without layers: it moves and is cut as one",
            )
        } else {
            t(
                "تبقى الطبقات بأسمائها وأماكنها وشفافيتها. النصوص تصير صورًا، وقد لا تظهر الظلال وتعديلات الألوان",
                "Layers keep their names, places and opacity. Texts become pictures, and shadows and colour changes may be missing",
            )
        };
        hint(ui, about);
        ui.add_space(8.0);
        let free = self.work.is_none();
        let (width, mut go) = (ui.available_width(), false);
        ui.add_enabled_ui(free, |ui| {
            let about = Tip(t("افتح", "Open"), t("الملف الأصلي لا يتغير", "The file itself does not change"), "");
            go = button(ui, Some(icons::PLUS), about.0, true, width, about).clicked();
        });
        if go {
            if let Some((file, wish)) = self.psd.take() {
                self.start_layers(file, wish, ui.ctx().clone());
            }
        }
    }

    fn sheets_page(&mut self, ui: &mut Ui) {
        let Some((file, count, from, to)) = &mut self.sheets else { return };
        label(ui, &file.file_name().unwrap_or_default().to_string_lossy(), 14.0, TEXT);
        if *count > 1 {
            let text = if rtl() { format!("عدد صفحاته {count}") } else { format!("It has {count} pages") };
            hint(ui, &text);
            let numbers = |a: usize| (a..=*count).map(|n| (n, n.to_string())).collect::<Vec<_>>();
            choose(ui, t("من صفحة", "From page"), from, &numbers(1));
            *to = (*to).max(*from);
            choose(ui, t("إلى صفحة", "To page"), to, &numbers(*from));
        }
        hint(
            ui,
            t(
                "كل صفحة تصير صفحة في مشروعك، وتكتب وترسم فوقها. الكلام الذي فيها صورة، فلا يمكن تعديله",
                "Every page becomes a page of your project, to write and draw over. Its own text is a picture and cannot be edited",
            ),
        );
        ui.add_space(8.0);
        let free = self.work.is_none();
        let (width, mut go) = (ui.available_width(), false);
        ui.add_enabled_ui(free, |ui| {
            let about = Tip(
                t("إضافة الصفحات", "Add the pages"),
                t("تُضاف بعد الصفحة المفتوحة", "They go after the open page"),
                "",
            );
            go = button(ui, Some(icons::PLUS), about.0, true, width, about).clicked();
        });
        if go {
            if let Some((file, _, from, to)) = self.sheets.take() {
                self.start_bringing(file, from - 1..to, ui.ctx().clone());
            }
        }
    }

    /// Whether a video gets every page, and how they follow each other.
    fn film_choice(&mut self, ui: &mut Ui) -> bool {
        let d = &mut self.dialog;
        segmented(ui, &mut d.film, &[(true, t("كل الصفحات", "All pages")), (false, t("هذه الصفحة", "This page"))]);
        if d.film {
            let turns = [
                (Turn::Fade, t("تلاشٍ", "Fade")),
                (Turn::Slide, t("انزلاق", "Slide")),
                (Turn::Cut, t("بلا انتقال", "None")),
            ];
            label(ui, t("بين الصفحات", "Between pages"), 13.0, WEAK);
            segmented(ui, &mut d.turn, &turns);
            number(ui, t("ثواني الصفحة", "Page seconds"), &mut d.still, 1.0..=30.0, 5.0, "s");
            hint(
                ui,
                t(
                    "للصفحات الثابتة. الصفحة التي فيها حركة أو صوت تأخذ طولها الكامل",
                    "For still pages. A page with movement or sound takes its whole length",
                ),
            );
        }
        d.film
    }

    /// The rest of the export window for a PDF, or for a picture of each page.
    fn export_sheets(&mut self, ui: &mut Ui, format: &'static str) {
        ui.add_space(4.0);
        let many = !self.project.pages.is_empty();
        let ids = if many { self.page_choice(ui) } else { self.project.page_ids() };
        label(ui, t("الدقة", "Resolution"), 13.0, WEAK);
        let uses = [(false, t("للشاشة، ملف أصغر", "Screen, smaller")), (true, t("للطباعة 300 DPI", "Print, 300 DPI"))];
        segmented(ui, &mut self.dialog.print, &uses);
        let print = self.dialog.print;
        ui.add_space(8.0);
        let free = self.export.is_none() && !ids.is_empty();
        let width = ui.available_width();
        ui.add_enabled_ui(free, |ui| {
            let head = t("تصدير", "Export");
            let about = Tip(head, t("تختار مكان الحفظ", "You choose where"), "");
            let text = match (many, rtl()) {
                (true, true) => format!("اختر المكان وصدّر. الصفحات: {}", ids.len()),
                (true, false) => format!("Choose place and export. Pages: {}", ids.len()),
                _ => t("اختر المكان وصدّر", "Choose place and export").to_string(),
            };
            if !button(ui, Some(icons::EXPORT), &text, true, width, about).clicked() {
                return;
            }
            let ctx = ui.ctx().clone();
            if format == "pdf" {
                let name = format!("{}.pdf", self.project.name);
                let dialog = rfd::FileDialog::new().add_filter("PDF", &["pdf"]).set_file_name(name);
                let Some(out) = dialog.save_file() else { return };
                self.flush();
                self.export_pdf(out, ids, print, ctx);
            } else {
                let Some(folder) = rfd::FileDialog::new().pick_folder() else { return };
                self.flush();
                self.export_pages(&folder, &ids, print, ctx);
            }
            self.dialog.export = false;
        });
    }

    /// A small picture of the project in each size, to switch on and off.
    fn size_cards(&mut self, ui: &mut Ui) {
        let sizes = catalog::sizes();
        let (fill, at) = (self.dialog.fill, self.time);
        let version = format!("{}:{:?}:{at}", self.store.path.display(), self.modified);
        let project = self.project.with_whole_paths(self.store.dir());
        let mut clicked = None;
        grid(ui, sizes.len(), 80.0, 112.0, |ui, i, rect, response| {
            let (w, h, name, _) = sizes[i];
            let on = self.dialog.sizes[i];
            let top = Rect::from_min_size(rect.min, vec2(rect.width(), 74.0));
            ui.painter().rect_filled(top, RADIUS, BACK);
            let k = ((top.width() - 12.0) / w as f32).min((top.height() - 12.0) / h as f32);
            let area = Rect::from_center_size(top.center(), vec2(w as f32, h as f32) * k);
            match self.thumbs.sized(&version, (w, h), fill, at, &project) {
                Some(picture) => {
                    let uv = Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0));
                    let shade = if on { egui::Color32::WHITE } else { egui::Color32::from_gray(110) };
                    ui.painter().image(picture.id(), area, uv, shade);
                }
                None => _ = ui.painter().rect_filled(area, 2, RAISED),
            }
            let edge = if on {
                ACCENT
            } else if response.hovered() {
                WEAK
            } else {
                LINE
            };
            let width = if on { 2.0 } else { 1.0 };
            ui.painter().rect_stroke(top, RADIUS, egui::Stroke::new(width, edge), egui::StrokeKind::Inside);
            if on {
                let mark = top.right_top() + vec2(-11.0, 11.0);
                ui.painter().circle_filled(mark, 7.5, ACCENT);
                paint_icon(ui.painter(), mark, icons::CHECK, 10.0, BACK);
            }
            let line = |y: f32| Rect::from_min_size(egui::pos2(rect.min.x, y), vec2(rect.width(), 18.0));
            write(ui.painter(), line(top.max.y + 2.0), name, 12.0, if on { TEXT } else { WEAK }, Side::Center);
            write(ui.painter(), line(top.max.y + 18.0), &format!("{w}×{h}"), 11.0, FAINT, Side::Center);
            if response.clicked() {
                clicked = Some(i);
            }
        });
        if let Some(i) = clicked {
            self.dialog.sizes[i] = !self.dialog.sizes[i];
        }
        switch(ui, t("املأ الإطار", "Fill the frame"), &mut self.dialog.fill);
        hint(
            ui,
            t(
                "الفيديو أو الصورة التي تغطي الشاشة تبقى مغطية لها، فتُقص أطرافها بدل ظهور أشرطة. مشروعك لا يتغير",
                "A video or picture that covers the screen keeps covering it: its edges are cut instead of showing bars. Your project does not change",
            ),
        );
    }

    fn settings_page(&mut self, ui: &mut Ui) {
        let tall = (ui.ctx().content_rect().height() - 130.0).max(200.0);
        egui::ScrollArea::vertical().max_height(tall).min_scrolled_height(tall).show(ui, |ui| self.all_settings(ui));
    }

    fn all_settings(&mut self, ui: &mut Ui) {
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
        self.graphics_settings(ui);
        ui.add_space(8.0);
        let version = env!("CARGO_PKG_VERSION");
        label(ui, &format!("Motion Studio {version}"), 15.0, TEXT);
        let mut ask = !self.settings.no_news;
        if switch(ui, t("نبّهني عند صدور نسخة جديدة", "Tell me of new versions"), &mut ask) {
            self.settings.no_news = !ask;
            self.settings.save();
            if ask {
                self.settings.old_news.clear();
                self.look_for_news(ui.ctx());
            }
        }
        hint(
            ui,
            t(
                "يسأل GitHub مرة في اليوم، ولا يرسل شيئًا عنك أو عن مشاريعك",
                "Asks GitHub once a day, and sends nothing about you or your projects",
            ),
        );
    }

    fn graphics_settings(&mut self, ui: &mut Ui) {
        label(ui, t("الرسم", "Drawing"), 15.0, TEXT);
        let ways = [
            ("", t("تلقائي", "Automatic")),
            (graphics::CARD, t("كرت الشاشة", "Graphics card")),
            (graphics::PROCESSOR, t("المعالج", "Processor")),
        ];
        let mut way = ways.iter().map(|w| w.0).find(|w| *w == self.settings.graphics).unwrap_or_default();
        if segmented(ui, &mut way, &ways) {
            self.settings.graphics = way.into();
            self.settings.save();
            graphics::follow(&self.settings);
        }
        let (speed, busy) = lock(&self.speed).clone();
        if let Some(s) = &speed {
            if s.card.is_empty() {
                hint(ui, t("لا يوجد كرت شاشة يمكن استخدامه", "There is no graphics card that can be used"));
            } else {
                hint(ui, &s.card);
            }
            let mut line = |name: &str, (own, card): (f32, Option<f32>)| {
                let Some(card) = card.filter(|_| own > 0.0) else { return };
                let text = if rtl() {
                    format!("{name}: المعالج {own:.0}، الكرت {card:.0}")
                } else {
                    format!("{name}: processor {own:.0}, card {card:.0}")
                };
                hint(ui, &text);
            };
            line(t("المؤثرات والطبقات، مللي ثانية للإطار", "Effects and layers, ms a frame"), s.drawing);
            line(t("قراءة فيديو 4K", "Reading 4K video"), s.reading);
            line(t("كتابة MP4", "Writing MP4"), s.writing);
        }
        let about = Tip(
            t("قِس السرعة", "Measure the speed"),
            t(
                "يقارن المعالج بكرت الشاشة في ثوانٍ. «تلقائي» يستخدم الأسرع",
                "Compares the processor with the graphics card in some seconds. Automatic uses the faster one",
            ),
            "",
        );
        let text = if busy { t("يقيس…", "Measuring…") } else { t("قِس السرعة", "Measure the speed") };
        ui.add_enabled_ui(!busy, |ui| {
            let width = ui.available_width();
            if button(ui, Some(icons::GAUGE), text, false, width, about).clicked() {
                self.measure_speed(Duration::ZERO, ui.ctx());
            }
        });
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
        ("PageUp / PageDown", t("الصفحة السابقة أو التالية", "Previous or next page")),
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
