//! The sections: media, text, shapes, audio, transitions, effects, templates and the assistant.
use super::lang::{rtl, t};
use super::theme::*;
use super::widgets::*;
use super::{catalog, icons, lock, App, Kind, Section, Tools};
use crate::{facts, files, own, rhythm};
use eframe::egui::{self, pos2, vec2, Align2, Color32, Id, Rect, Sense, Ui};
use std::path::PathBuf;
use std::time::SystemTime;
use studio_core::*;
use studio_render::media;

/// Earlier projects, and when they were read.
type Recent = (f64, Vec<(Store, Project, Option<SystemTime>)>);

pub struct State {
    pub recent: Option<Recent>,
    /// Which end of a clip a transition goes on.
    ends: Ends,
    seconds: f32,
    /// Beats each clip stays.
    every: usize,
    shape_color: String,
    title: String,
    whole_project: bool,
    /// Which of `catalog::template_groups` is shown.
    group: usize,
    /// The user's own templates, and when they were looked for.
    own: Option<(f64, Vec<own::Own>)>,
    /// The one that is about to be deleted.
    doomed: Option<own::Own>,
    pub(super) shelf: super::shelf::State,
    pub(super) collage: super::collage::State,
}

#[derive(Clone, Copy, PartialEq)]
enum Ends {
    In,
    Out,
    Both,
}

impl Default for State {
    fn default() -> Self {
        Self {
            recent: None,
            ends: Ends::In,
            seconds: 0.6,
            every: 2,
            shape_color: "#ff6a4d".into(),
            title: String::new(),
            whole_project: false,
            group: 0,
            own: None,
            doomed: None,
            shelf: Default::default(),
            collage: Default::default(),
        }
    }
}

fn clock(seconds: f32) -> String {
    format!("{}:{:02}", seconds as u32 / 60, seconds as u32 % 60)
}

fn sections() -> [(Section, char, Tip); 8] {
    [
        (
            Section::Media,
            icons::MEDIA,
            Tip(t("وسائط", "Media"), t("أضف فيديو وصورًا من جهازك", "Add videos and pictures"), ""),
        ),
        (
            Section::Text,
            icons::TEXT,
            Tip(t("نص", "Text"), t("عناوين وترجمة بأشكال جاهزة", "Titles and subtitles with ready looks"), ""),
        ),
        (
            Section::Shapes,
            icons::SHAPES,
            Tip(t("أشكال", "Shapes"), t("أشكال جاهزة ورسم بالفرشاة", "Ready shapes and a brush"), ""),
        ),
        (
            Section::Audio,
            icons::AUDIO,
            Tip(t("صوت", "Audio"), t("موسيقى وتسجيل وحذف السكتات", "Music, recording, and silence removal"), ""),
        ),
        (
            Section::Transitions,
            icons::TRANSITIONS,
            Tip(
                t("حركة", "Motion"),
                t("انتقالات وحركات للمقطع المحدد", "Transitions and movement for the selection"),
                "",
            ),
        ),
        (
            Section::Effects,
            icons::EFFECTS,
            Tip(t("مؤثرات", "Effects"), t("فلاتر وألوان وضبابية", "Filters, colours and blur"), ""),
        ),
        (
            Section::Templates,
            icons::TEMPLATES,
            Tip(t("قوالب", "Templates"), t("تصاميم متحركة جاهزة", "Ready animated designs"), ""),
        ),
        (
            Section::Assistant,
            icons::AI,
            Tip(
                t("ذكاء", "Claude"),
                t("اطلب ما تريد وClaude يبنيه أمامك", "Ask, and Claude builds it as you watch"),
                "",
            ),
        ),
    ]
}

impl App {
    pub(super) fn library(&mut self, ui: &mut Ui) {
        const RAIL: f32 = 66.0;
        let full = ui.max_rect();
        let (rail, body) = if rtl() {
            full.split_left_right_at_x(full.max.x - RAIL)
        } else {
            full.split_left_right_at_x(full.min.x + RAIL)
        };
        let (rail, body) = if rtl() { (body, rail) } else { (rail, body) };
        ui.painter().rect_filled(rail, 0, BACK);
        let tall = ((rail.height() - 12.0) / 8.0).min(60.0);
        for (i, (section, icon, about)) in sections().into_iter().enumerate() {
            let min = pos2(rail.min.x + 5.0, rail.min.y + 6.0 + i as f32 * tall);
            let rect = Rect::from_min_size(min, vec2(RAIL - 10.0, tall - 4.0));
            let response = ui.interact(rect, Id::unique(("section", i)), Sense::click());
            let on = self.section == section;
            if on || response.hovered() {
                ui.painter().rect_filled(rect, RADIUS, if on { ACCENT_SOFT } else { RAISED });
            }
            let color = if on {
                ACCENT
            } else if response.hovered() {
                TEXT
            } else {
                WEAK
            };
            let names = tall >= 42.0;
            let at = rect.center() - vec2(0.0, if names { 9.0 } else { 0.0 });
            paint_icon(ui.painter(), at, icon, 22.0, color);
            if names {
                let below = Rect::from_center_size(rect.center() + vec2(0.0, 14.0), vec2(rect.width(), 16.0));
                write(ui.painter(), below, about.0, 11.5, color, Side::Center);
            }
            if tip(response, about).clicked() {
                self.section = section;
            }
        }
        let body = body.shrink2(vec2(12.0, 10.0));
        ui.scope_builder(egui::UiBuilder::new().max_rect(body), |ui| {
            ui.set_clip_rect(body.expand2(vec2(6.0, 10.0)));
            if self.section == Section::Assistant {
                return self.assistant(ui);
            }
            egui::ScrollArea::vertical().id_salt(format!("{:?}", self.section)).auto_shrink(false).show(ui, |ui| {
                match self.section {
                    Section::Media => self.media_section(ui),
                    Section::Text => self.text_section(ui),
                    Section::Shapes => self.shapes_section(ui),
                    Section::Audio => self.audio_section(ui),
                    Section::Transitions => self.motion_section(ui),
                    Section::Effects => self.effects_section(ui),
                    Section::Templates => self.templates_section(ui),
                    Section::Assistant => {}
                }
                ui.add_space(12.0);
            });
        });
    }

    /// Offers to install ffmpeg when it is missing.
    pub(super) fn tools_notice(&mut self, ui: &mut Ui) {
        let state = *lock(&self.tools);
        if matches!(state, Tools::Ready | Tools::Installed | Tools::Checking) {
            return;
        }
        notice(ui, ACCENT_SOFT, |ui| {
            label(ui, t("أدوات الفيديو غير مثبتة", "Video tools are not installed"), 14.0, TEXT);
            hint(
                ui,
                t(
                    "الفيديو والصوت وتصدير MP4 تعمل ببرنامج ffmpeg المجاني. الصور والنصوص تعمل بدونه.",
                    "Video, sound and MP4 export use the free ffmpeg program. Pictures and text work without it.",
                ),
            );
            if state == Tools::Installing {
                row(ui, 30.0, |ui| {
                    ui.add(egui::Spinner::new().color(ACCENT));
                    let text = t("يثبّت الآن، قد يأخذ دقائق…", "Installing, this can take minutes…");
                    label(ui, text, 13.0, TEXT);
                });
                return;
            }
            let about = Tip(
                t("تثبيت ffmpeg", "Install ffmpeg"),
                t("يثبّته عبر winget، متجر البرامج الرسمي في ويندوز", "Uses winget, Windows' own program installer"),
                "",
            );
            if cfg!(windows) {
                let width = ui.available_width();
                if button(ui, Some(icons::DOWNLOAD), t("ثبّتها الآن", "Install now"), true, width, about).clicked()
                {
                    self.install_tools(ui.ctx());
                }
            } else {
                hint(ui, t("ثبّت حزمة ffmpeg من نظامك", "Install your system's ffmpeg package"));
            }
        });
        ui.add_space(4.0);
    }

    fn install_tools(&mut self, ctx: &egui::Context) {
        let (tools, ctx) = (self.tools.clone(), ctx.clone());
        *lock(&tools) = Tools::Installing;
        std::thread::spawn(move || {
            let mut command = std::process::Command::new("winget");
            command.args(["install", "--id", "Gyan.FFmpeg", "-e", "--source", "winget"]).args([
                "--accept-source-agreements",
                "--accept-package-agreements",
                "--disable-interactivity",
            ]);
            #[cfg(windows)]
            std::os::windows::process::CommandExt::creation_flags(&mut command, 0x0800_0000);
            let result = command.output();
            let found = media::available();
            if !found {
                crate::report::log(&format!("winget: {result:?}"));
            }
            *lock(&tools) = if found { Tools::Installed } else { Tools::Missing };
            ctx.request_repaint();
        });
    }

    fn import_button(&mut self, ui: &mut Ui, sounds: bool) {
        let about = Tip(t("إضافة ملفات", "Add files"), t("اختر ملفًا أو أكثر من جهازك", "Choose one or more files"), "");
        let (width, text) = (ui.available_width(), t("أضف ملفات", "Add files"));
        if button(ui, Some(icons::PLUS), text, true, width, about).clicked() {
            let kinds: Vec<&str> = if sounds {
                media::SOUNDS.to_vec()
            } else {
                [&media::VIDEOS[..], &media::IMAGES, &media::SOUNDS, &["pdf", "psd"]].concat()
            };
            let files = rfd::FileDialog::new().add_filter(t("وسائط", "Media"), &kinds).pick_files();
            self.import(files.unwrap_or_default());
        }
    }

    fn media_section(&mut self, ui: &mut Ui) {
        title(ui, t("الوسائط", "Media"));
        self.tools_notice(ui);
        self.import_button(ui, false);
        hint(
            ui,
            t(
                "أو اسحب الملفات إلى النافذة. اضغط على ملف ليُضاف، أو اسحبه إلى مكانه في الخط الزمني.",
                "Or drop files on the window. Click a file to add it, or drag it to its place on the timeline.",
            ),
        );
        let files: Vec<String> = self.project.media.iter().filter(|m| !is_sound(m)).cloned().collect();
        // Near the top while its pictures are selected.
        let first = !self.collage_ids().is_empty();
        for collage in [first, !first] {
            if collage {
                section(ui, t("كولاج", "Collage"), true, |ui| self.collage(ui));
            } else {
                self.files(ui, &files);
            }
        }
    }

    fn files(&mut self, ui: &mut Ui, files: &[String]) {
        if files.is_empty() {
            let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 130.0), Sense::hover());
            ui.painter().rect_filled(rect, 12, BACK);
            let middle = rect.center();
            paint_icon(ui.painter(), middle - vec2(0.0, 16.0), icons::DOWNLOAD, 34.0, FAINT);
            let words = Rect::from_center_size(middle + vec2(0.0, 24.0), vec2(rect.width() - 20.0, 22.0));
            write(ui.painter(), words, t("لا توجد ملفات بعد", "No files yet"), 13.0, WEAK, Side::Center);
            return;
        }
        let mut add = None;
        let mut remove = None;
        grid(ui, files.len(), 118.0, 98.0, |ui, i, rect, response| {
            let path = &files[i];
            let file = self.store.dir().join(path);
            let name = file.file_name().unwrap_or_default().to_string_lossy().into_owned();
            let facts = self.thumbs.facts(&file);
            let seconds = facts.map_or(0.0, |f| f.seconds);
            let used = self.project.layers.iter().any(|l| file_of(l).is_some_and(|p| p == path));
            if is_sound(path) {
                card(ui, rect, &response, None, &name, false);
                let middle = pos2(rect.center().x, rect.min.y + 38.0);
                paint_icon(ui.painter(), middle, icons::AUDIO, 30.0, Color32::from_rgb(92, 200, 150));
            } else {
                // A little in, as many videos start black.
                let picture = facts.and_then(|_| self.thumbs.file(&file, seconds, 1, 8));
                card(ui, rect, &response, picture, &name, false);
            }
            if seconds > 0.0 {
                let at = pos2(rect.max.x - 6.0, rect.max.y - 27.0);
                let g = ui.painter().layout_no_wrap(clock(seconds), egui::FontId::proportional(11.0), TEXT);
                let back = Align2::RIGHT_BOTTOM.anchor_size(at, g.size()).expand2(vec2(4.0, 0.0));
                ui.painter().rect_filled(back, 4, Color32::from_black_alpha(170));
                ui.painter().galley(back.min + vec2(4.0, 0.0), g, TEXT);
            }
            if used {
                let at = pos2(rect.min.x + 12.0, rect.min.y + 12.0);
                ui.painter().circle_filled(at, 8.0, GOOD);
                paint_icon(ui.painter(), at, icons::CHECK, 11.0, BACK);
            }
            response.dnd_set_drag_payload(path.clone());
            response.context_menu(|ui| {
                if menu_item(ui, icons::PLUS, t("أضف إلى الخط الزمني", "Add to timeline"), "", true) {
                    add = Some((path.clone(), false));
                }
                if menu_item(ui, icons::CLOCK, t("أضف عند المؤشر", "Add at playhead"), "", true) {
                    add = Some((path.clone(), true));
                }
                if menu_item(ui, icons::DELETE, t("أزل من المكتبة", "Remove from library"), "", !used) {
                    remove = Some(path.clone());
                }
            });
            if response.on_hover_text(path).clicked() {
                add = Some((path.clone(), false));
            }
        });
        if let Some((path, here)) = add {
            let at = here.then_some(self.time);
            self.place(&path, at);
        }
        if let Some(path) = remove {
            self.change(Command::RemoveMedia { path });
        }
    }

    fn text_section(&mut self, ui: &mut Ui) {
        title(ui, t("النص", "Text"));
        hint(ui, t("اضغط على شكل ليُضاف عند المؤشر، ثم اكتب نصك", "Click a look to add it, then type your words"));
        let looks = catalog::text_looks();
        let mut add = None;
        if crate::speech::OFFERED {
            self.speech_button(ui);
        }
        grid(ui, looks.len(), 118.0, 92.0, |ui, i, rect, response| {
            let look = &looks[i];
            let lively = look.motion.is_some() || look.enter.is_some() || look.text.reveal != Reveal::None;
            let key = format!("text:{i}:{}", rtl());
            let moving = lively && response.hovered();
            let picture = self.thumbs.design(ui.ctx(), &key, 1.9, moving, || {
                let mut p = Project {
                    width: 480,
                    height: 280,
                    duration: 2.0,
                    background: "#1c1e26".into(),
                    ..Project::default()
                };
                let big = catalog::TextLook { size: look.size.max(0.1) * 2.0, ..look.clone() };
                for c in catalog::add_text(&p, &big, t("مرحبا", "Hello"), 0.0, 2.0) {
                    let _ = apply(&mut p, c);
                }
                let _ = apply(&mut p, Command::Set { id: 1, prop: Prop::Y, value: 140.0 });
                p
            });
            card(ui, rect, &response, picture, look.name, false);
            if response.clicked() {
                add = Some(i);
            }
        });
        if let Some(i) = add {
            let (start, end) = self.slot();
            let commands = catalog::add_text(&self.project, &looks[i], t("اكتب هنا", "Your text"), start, end);
            self.change_all(commands);
        }
        section(ui, t("ترجمة مكتوبة", "Subtitles"), true, |ui| {
            hint(
                ui,
                t("افتح ملف SRT أو VTT ليظهر كل سطر في وقته", "Open an SRT or VTT file to show each line on time"),
            );
            let about = Tip(t("ملف ترجمة", "Subtitle file"), t("كل الأسطر في صف واحد", "All lines on one row"), "");
            let (width, text) = (ui.available_width(), t("أضف ملف ترجمة", "Add subtitle file"));
            if button(ui, Some(icons::SUBTITLES), text, false, width, about).clicked() {
                let file = rfd::FileDialog::new().add_filter(t("ترجمة", "Subtitles"), &["srt", "vtt"]).pick_file();
                if let Some(path) = file {
                    self.subtitles(&path);
                }
            }
        });
    }

    fn shapes_section(&mut self, ui: &mut Ui) {
        title(ui, t("الأشكال", "Shapes"));
        color(ui, t("لون الشكل", "Shape colour"), &mut self.library.shape_color);
        let side = self.project.width.min(self.project.height) as f32;
        let shade = self.library.shape_color.clone();
        let shapes = catalog::shapes(side, &shade);
        let mut add = None;
        grid(ui, shapes.len(), 78.0, 86.0, |ui, i, rect, response| {
            let (_, name) = &shapes[i];
            let picture = self.thumbs.design(ui.ctx(), &format!("shape:{i}:{shade}"), 0.0, false, || {
                let mut p = Project { width: 160, height: 130, background: "#1c1e26".into(), ..Project::default() };
                let content = catalog::shapes(215.0, &shade).swap_remove(i).0;
                let _ = apply(&mut p, Command::AddLayer { layer: LayerSpec { content, ..LayerSpec::default() } });
                p
            });
            card(ui, rect, &response, picture, name, false);
            if response.clicked() {
                add = Some(i);
            }
        });
        if let Some(i) = add {
            let (start, end) = self.slot();
            let content = shapes[i].0.clone();
            let layer = LayerSpec { content, start: Some(start), end: Some(end), ..LayerSpec::default() };
            self.change(Command::AddLayer { layer });
        }
        section(ui, t("رسوم بيانية وجداول ورمز QR", "Charts, tables and QR codes"), true, |ui| {
            self.figures(ui)
        });
        section(ui, t("ملصقات", "Stickers"), true, |ui| self.stickers(ui));
        let (w, h) = (self.project.width as f32, self.project.height as f32);
        let all = catalog::particles(w, h);
        let mut add = None;
        section(ui, t("جسيمات", "Particles"), true, |ui| {
            hint(ui, t("تتحرك فوق الفيديو كله", "They move over the whole video"));
            grid(ui, all.len(), 78.0, 86.0, |ui, i, rect, response| {
                let kind = all[i].kind;
                let picture =
                    self.thumbs.design(ui.ctx(), &format!("particles:{kind:?}"), 1.0, response.hovered(), || {
                        let mut p =
                            Project { width: 320, height: 260, background: "#1a2436".into(), ..Project::default() };
                        p.duration = 5.0;
                        let mut content = catalog::particles(320.0, 260.0)[i].clone();
                        content.size = 2.4;
                        content.amount *= 0.4;
                        let content = Content::Particles(content);
                        let _ =
                            apply(&mut p, Command::AddLayer { layer: LayerSpec { content, ..LayerSpec::default() } });
                        p
                    });
                card(ui, rect, &response, picture, catalog::particle(kind), false);
                if response.clicked() {
                    add = Some(i);
                }
            });
        });
        if let Some(i) = add {
            let (start, end) = self.slot();
            let content = Content::Particles(all[i].clone());
            let layer = LayerSpec { content, start: Some(start), end: Some(end), ..LayerSpec::default() };
            self.change(Command::AddLayer { layer });
        }
        section(ui, t("رسم حر", "Freehand"), true, |ui| {
            hint(ui, t("شغّل الفرشاة ثم ارسم فوق الفيديو", "Turn the brush on, then draw on the picture"));
            let about = Tip(
                t("الفرشاة", "Brush"),
                t("اسحب على اللوحة لترسم. Esc للخروج", "Drag on the canvas to draw. Esc to finish"),
                "",
            );
            let on = self.brush.on;
            let text = if on {
                t("إنهاء الرسم", "Finish drawing")
            } else {
                t("ابدأ الرسم", "Start drawing")
            };
            let width = ui.available_width();
            if button(ui, Some(icons::BRUSH), text, on, width, about).clicked() {
                self.take(super::hand::Tool::None);
                self.brush.on = !on;
                self.playing = false;
            }
            color(ui, t("لون الفرشاة", "Brush colour"), &mut self.brush.color);
            number(ui, t("السماكة", "Width"), &mut self.brush.width, 1.0..=120.0, 14.0, "");
        });
    }

    /// The music as a picture that moves with it.
    fn waves(&mut self, ui: &mut Ui) {
        let (w, h) = (self.project.width as f32, self.project.height as f32);
        let all = catalog::waves(w.min(h), "#ffffff");
        let mut add = None;
        section(ui, t("موجة الصوت", "Sound wave"), true, |ui| {
            hint(ui, t("رسم يتحرك مع الموسيقى فوق الفيديو", "A drawing that moves with the music over the video"));
            grid(ui, all.len(), 78.0, 86.0, |ui, i, rect, response| {
                let kind = all[i].kind;
                let picture = self.thumbs.design(ui.ctx(), &format!("wave:{kind:?}"), 1.0, false, || {
                    let mut p = Project { width: 320, height: 260, background: "#1a2436".into(), ..Project::default() };
                    let content = catalog::wave_sample(kind);
                    let _ = apply(&mut p, Command::AddLayer { layer: LayerSpec { content, ..LayerSpec::default() } });
                    p
                });
                card(ui, rect, &response, picture, catalog::wave(kind), false);
                if response.clicked() {
                    add = Some(i);
                }
            });
        });
        if let Some(i) = add {
            let (start, end) = self.slot();
            // As long as the music there.
            let music = self.project.layers.iter().filter(|l| matches!(l.content, Content::Audio { .. }));
            let end = music.filter(|l| l.active(start)).map(|l| l.end).fold(end, f32::max);
            // A circle in the middle, the others in the lower part.
            let y = if all[i].kind == WaveKind::Circle { h / 2.0 } else { h * 0.78 };
            let content = Content::Wave(all[i].clone());
            let layer = LayerSpec { content, start: Some(start), end: Some(end), y: Some(y), ..LayerSpec::default() };
            self.change(Command::AddLayer { layer });
            if !self.project.layers.iter().any(Layer::is_media) {
                self.note(t("أضف موسيقى لتتحرك الموجة معها", "Add music for the wave to move with"));
            }
        }
    }

    fn audio_section(&mut self, ui: &mut Ui) {
        title(ui, t("الصوت", "Audio"));
        self.tools_notice(ui);
        self.import_button(ui, true);
        let width = ui.available_width();
        if let Some(r) = &self.recorder {
            let (level, since) = (*lock(&r.level), r.since.elapsed().as_secs_f32());
            let (rect, _) = ui.allocate_exact_size(vec2(width, 8.0), Sense::hover());
            ui.painter().rect_filled(rect, 4, BACK);
            let loud = Rect::from_min_size(rect.min, vec2(width * level.sqrt().min(1.0), 8.0));
            ui.painter().rect_filled(loud, 4, if level > 0.95 { BAD } else { GOOD });
            ui.ctx().request_repaint();
            let text = if rtl() {
                format!("أوقف التسجيل {}", clock(since))
            } else {
                format!("Stop {}", clock(since))
            };
            let about =
                Tip(t("إيقاف", "Stop"), t("يضع التسجيل في الخط الزمني", "Puts the recording on the timeline"), "");
            if button(ui, Some(icons::STOP), &text, true, width, about).clicked() {
                self.finish_recording();
            }
        } else {
            let about = Tip(
                t("تسجيل صوتك", "Record your voice"),
                t(
                    "يسجّل من الميكروفون والفيديو يعمل أمامك. استخدم سماعة رأس حتى لا يُسجّل صوت الفيديو",
                    "Records while the video plays. Use headphones so that its sound is not recorded",
                ),
                "",
            );
            let read = Tip(
                t("تعليق صوتي", "Speech from text"),
                t("اكتب نصًا وينطقه التطبيق بصوت تختاره", "Type a text, and a voice you choose reads it"),
                "",
            );
            let text = t("انطق نصًا مكتوبًا", "Read a text aloud");
            if button(ui, Some(icons::TEXT), text, false, width, read).clicked() {
                (self.narration.open, self.narration.write) = (true, true);
            }
            let text = t("سجّل من الميكروفون", "Record microphone");
            if button(ui, Some(icons::MIC), text, false, width, about).clicked() {
                match super::recorder::Recorder::start(&self.store.dir().join("recordings"), self.time) {
                    Ok(r) => {
                        self.recorder = Some(r);
                        self.playing = true;
                    }
                    Err(e) => {
                        crate::report::log(&e);
                        self.toast(
                            Kind::Bad,
                            t(
                                "لا يمكن الوصول إلى الميكروفون. تأكد أنه متصل ومسموح في إعدادات ويندوز",
                                "The microphone cannot be used. Check that it is connected and allowed in Windows settings",
                            ),
                            None,
                        );
                    }
                }
            }
        }
        let files: Vec<String> = self.project.media.iter().filter(|m| is_sound(m)).cloned().collect();
        self.files(ui, &files);
        self.ready_sounds(ui);
        section(ui, t("القص على الإيقاع", "Cut to the beat"), true, |ui| self.beat_tools(ui, width));
        self.waves(ui);
        section(ui, t("أدوات المقطع المحدد", "Tools for the selected clip"), true, |ui| {
            let layer = self.current().cloned();
            let video = layer.as_ref().is_some_and(|l| matches!(l.content, Content::Video { .. }) && !l.muted);
            let sound = layer.as_ref().is_some_and(|l| l.is_media() && !l.reverse);
            if !video && !sound {
                hint(ui, t("حدد مقطع فيديو أو صوت في الخط الزمني", "Select a video or sound on the timeline"));
            }
            let detach = Tip(
                t("فصل الصوت", "Detach sound"),
                t("يضع صوت الفيديو في مقطع مستقل لتحرره وحده", "Moves a video's sound to its own clip"),
                "",
            );
            ui.add_enabled_ui(video, |ui| {
                if button(ui, Some(icons::DETACH), t("افصل الصوت عن الفيديو", "Detach sound"), false, width, detach)
                    .clicked()
                {
                    if let Some(l) = &layer {
                        self.change(Command::DetachAudio { id: l.id });
                    }
                }
            });
            let clean = layer.as_ref().is_some_and(|l| l.denoise > 0.0);
            let about = Tip(
                t("إزالة الضجيج", "Remove noise"),
                t("يخفف صوت المروحة والهواء والطنين من التسجيل", "Takes fans, wind and hum out of a recording"),
                "",
            );
            let any = layer.as_ref().is_some_and(|l| l.is_media());
            ui.add_enabled_ui(any, |ui| {
                if button(ui, Some(icons::ERASER), t("أزل الضجيج", "Remove noise"), clean, width, about).clicked()
                {
                    if let Some(l) = &layer {
                        let denoise = Some(if clean { 0.0 } else { 0.5 });
                        self.change(Command::SetSound { id: l.id, denoise, duck: None });
                    }
                }
            });
            let low = layer.as_ref().is_some_and(|l| l.duck > 0.0);
            let about = Tip(
                t("خفض الموسيقى", "Duck the music"),
                t(
                    "حدد مقطع الموسيقى. ينخفض وحده عندما يُسمع صوت آخر ثم يعود",
                    "Select the music. It goes down by itself while another sound is heard, then comes back",
                ),
                "",
            );
            ui.add_enabled_ui(any, |ui| {
                let text = t("اخفضه أثناء الكلام", "Lower it under speech");
                if button(ui, Some(icons::DOWN), text, low, width, about).clicked() {
                    if let Some(l) = &layer {
                        let duck = Some(if low { 0.0 } else { 0.6 });
                        self.change(Command::SetSound { id: l.id, denoise: None, duck });
                    }
                }
            });
            let quiet = Tip(
                t("حذف السكتات", "Remove silences"),
                t(
                    "يقص الأجزاء الصامتة ويقرّب الكلام من بعضه. يمكنك التراجع",
                    "Cuts out silent parts and closes the gaps. You can undo it",
                ),
                "",
            );
            ui.add_enabled_ui(sound, |ui| {
                let text = t("احذف السكتات", "Remove silences");
                if button(ui, Some(icons::CUT_SILENCE), text, false, width, quiet).clicked() {
                    if let Some(l) = &layer {
                        self.remove_silences(l, ui.ctx());
                    }
                }
            });
        });
    }

    fn beat_tools(&mut self, ui: &mut Ui, width: f32) {
        hint(
            ui,
            t(
                "يرتّب لقطات الصف واحدة بعد الأخرى، ويقص كل لقطة لتنتهي مع ضربة من الموسيقى",
                "Puts the clips of a row one after another and trims each to end on a beat of the music",
            ),
        );
        let every = [(1, t("ضربة", "1 beat")), (2, t("2", "2")), (4, t("4", "4")), (8, t("8", "8"))];
        segmented(ui, &mut self.library.every, &every);
        let about = Tip(
            t("القص على الإيقاع", "Cut to the beat"),
            t(
                "اختر كم ضربة تبقى كل لقطة. لا تُمدّد لقطة أطول من ملفها، ويمكنك التراجع",
                "Pick how many beats each clip stays. No clip gets longer than its file, and you can undo it",
            ),
            "",
        );
        let text = t("رتّب اللقطات على الإيقاع", "Arrange clips on the beat");
        if button(ui, Some(icons::BEAT), text, true, width, about).clicked() {
            self.cut_to_beat(ui.ctx());
        }
    }

    /// Arranges the row of the selected clip, or the row with the most videos and pictures.
    fn cut_to_beat(&mut self, ctx: &egui::Context) {
        let visual = |l: &&Layer| matches!(l.content, Content::Video { .. } | Content::Image { .. });
        let chosen = self.current().filter(visual).map(|l| l.id);
        let many = |l: &&Layer| self.project.layers.iter().filter(|o| o.row() == l.row()).count();
        let id = chosen.or_else(|| self.project.layers.iter().filter(visual).max_by_key(many).map(|l| l.id));
        let Some(id) = id else {
            return self.note(t("أضف فيديوهات أو صورًا أولًا", "Add videos or pictures first"));
        };
        let Some(music) = rhythm::music(&self.project).cloned() else {
            return self.note(t("ضع الموسيقى في الخط الزمني أولًا", "Put the music on the timeline first"));
        };
        let Some(path) = file_of(&music).map(str::to_string) else { return };
        let Some(found) = self.beats(&path, ctx) else {
            return self
                .note(t("يستمع إلى الموسيقى الآن، جرّب بعد لحظة", "Listening to the music, try again in a moment"));
        };
        let cut = found.and_then(|beats| {
            rhythm::cut(&self.project, self.store.dir(), id, &rhythm::in_project(&music, &beats), self.library.every)
        });
        match cut {
            Ok((command, met)) => {
                self.change(command);
                let text = if rtl() {
                    format!("لقطات تنتهي مع ضربة: {met}")
                } else {
                    format!("Clips that end on a beat: {met}")
                };
                self.toast(Kind::Good, text, None);
            }
            Err(e) => self.fail(e),
        }
    }

    fn remove_silences(&mut self, l: &Layer, ctx: &egui::Context) {
        let Some(path) = file_of(l).map(str::to_string) else { return };
        let wave = self.wave(&path, ctx);
        let wave = lock(&wave).clone();
        let Some(peaks) = wave else {
            self.note(t("يقرأ الصوت الآن، جرّب بعد لحظة", "Reading the sound, try again in a moment"));
            return;
        };
        let Some((ranges, gone)) = files::without_silence(l, &peaks) else {
            self.note(t("لا توجد سكتات واضحة في هذا المقطع", "There are no clear silences in this clip"));
            return;
        };
        self.change(Command::KeepRanges { id: l.id, ranges });
        let text = if rtl() {
            format!("حُذف {gone:.1} ثانية من الصمت")
        } else {
            format!("Removed {gone:.1} s of silence")
        };
        self.toast(Kind::Good, text, None);
    }

    fn motion_section(&mut self, ui: &mut Ui) {
        title(ui, t("الانتقالات", "Transitions"));
        let chosen = self.free();
        if chosen.is_empty() {
            hint(ui, t("حدد مقطعًا، ثم اختر كيف يظهر أو يختفي", "Select a clip, then pick how it appears or leaves"));
        }
        let ends =
            [(Ends::In, t("عند الظهور", "In")), (Ends::Out, t("عند الاختفاء", "Out")), (Ends::Both, t("كلاهما", "Both"))];
        segmented(ui, &mut self.library.ends, &ends);
        number(ui, t("المدة", "Length"), &mut self.library.seconds, 0.1..=3.0, 0.6, "s");
        let now = self.current().map(|l| (l.transition_in, l.transition_out, l.motion));
        let mut pick: Option<Option<TransitionKind>> = None;
        let out = self.library.ends == Ends::Out;
        grid(ui, TransitionKind::ALL.len() + 1, 84.0, 74.0, |ui, i, rect, response| {
            let shown = now.and_then(|(a, b, _)| if out { b } else { a }).map(|x| x.kind);
            if i == 0 {
                card(ui, rect, &response, None, t("بلا", "None"), now.is_some() && shown.is_none());
                paint_icon(ui.painter(), rect.center() - vec2(0.0, 11.0), icons::CLOSE, 20.0, FAINT);
                if response.clicked() {
                    pick = Some(None);
                }
                return;
            }
            let kind = TransitionKind::ALL[i - 1];
            let key = format!("transition:{kind:?}");
            let picture = self.thumbs.design(ui.ctx(), &key, 0.62, response.hovered(), || moving(Some(kind), None));
            card(ui, rect, &response, picture, catalog::transition(kind), shown == Some(kind));
            if response.clicked() {
                pick = Some(Some(kind));
            }
        });
        if let Some(kind) = pick {
            if self.need_selection(&chosen) {
                let (ends, seconds) = (self.library.ends, self.library.seconds);
                let commands = chosen.iter().filter_map(|id| {
                    let l = self.project.layer(*id)?;
                    let new =
                        kind.map(|kind| Transition { kind, seconds: seconds.min((l.end - l.start) / 2.0).max(0.05) });
                    let enter = if ends == Ends::Out { l.transition_in } else { new };
                    let exit = if ends == Ends::In { l.transition_out } else { new };
                    Some(Command::SetTransitions { id: *id, enter, exit })
                });
                let commands = commands.collect();
                self.change_all(commands);
            }
        }
        section(ui, t("حركة مستمرة", "Continuous motion"), true, |ui| {
            let mut pick = None;
            grid(ui, MotionKind::ALL.len() + 1, 84.0, 74.0, |ui, i, rect, response| {
                let shown = now.and_then(|n| n.2).map(|m| m.kind);
                if i == 0 {
                    card(ui, rect, &response, None, t("بلا", "None"), now.is_some() && shown.is_none());
                    paint_icon(ui.painter(), rect.center() - vec2(0.0, 11.0), icons::CLOSE, 20.0, FAINT);
                    if response.clicked() {
                        pick = Some(None);
                    }
                    return;
                }
                let kind = MotionKind::ALL[i - 1];
                let key = format!("motion:{kind:?}");
                let picture = self.thumbs.design(ui.ctx(), &key, 0.3, response.hovered(), || moving(None, Some(kind)));
                card(ui, rect, &response, picture, catalog::motion(kind), shown == Some(kind));
                if response.clicked() {
                    pick = Some(Some(Motion {
                        kind,
                        amount: 0.5,
                        speed: if kind == MotionKind::Spin { 0.25 } else { 1.0 },
                    }));
                }
            });
            if let Some(motion) = pick {
                if self.need_selection(&chosen) {
                    self.change_all(chosen.iter().map(|id| Command::SetMotion { id: *id, motion }).collect());
                }
            }
        });
    }

    /// Says what to do when a tool needs a selected layer and there is none.
    fn need_selection(&mut self, chosen: &[u64]) -> bool {
        if !chosen.is_empty() {
            return true;
        }
        self.note(if self.selected.is_empty() {
            t("حدد مقطعًا في الخط الزمني أولًا", "Select a clip on the timeline first")
        } else {
            t("هذا المقطع مقفل. افتح قفله أولًا", "This clip is locked. Unlock it first")
        });
        false
    }

    fn effects_section(&mut self, ui: &mut Ui) {
        title(ui, t("فلاتر جاهزة", "Looks"));
        let chosen = self.free();
        if chosen.is_empty() {
            hint(ui, t("حدد مقطعًا، ثم اضغط على فلتر ليُطبّق عليه", "Select a clip, then click a look to apply it"));
        }
        let current = self.current().map(|l| l.effects.clone()).unwrap_or_default();
        let looks = catalog::looks();
        let mut set = None;
        grid(ui, looks.len(), 84.0, 78.0, |ui, i, rect, response| {
            let (effects, name) = &looks[i];
            let picture = self.thumbs.effect(ui.ctx(), &format!("look{i}"), effects);
            card(ui, rect, &response, picture, name, current == *effects);
            if response.clicked() {
                set = Some(effects.clone());
            }
        });
        if let Some(effects) = set {
            if self.need_selection(&chosen) {
                // A second click takes the look off.
                let effects = if effects == current { Vec::new() } else { effects };
                let commands =
                    chosen.iter().map(|id| Command::SetEffects { id: *id, effects: effects.clone() }).collect();
                self.change_all(commands);
            }
        }
        let about = Tip(
            t("ألوان من ملف", "Colours from a file"),
            t(
                "يفتح ملف ألوان ‎.cube‎ من جهازك ويطبّقه على المقطع المحدد",
                "Opens a .cube colour file (LUT) and puts it on the selected clip",
            ),
            "",
        );
        let width = ui.available_width();
        if button(ui, Some(icons::OPEN), t("افتح ملف ألوان LUT", "Open a LUT file"), false, width, about).clicked()
            && self.need_selection(&chosen)
        {
            let dialog = rfd::FileDialog::new().add_filter("LUT", &[studio_render::lut::KIND]);
            if let Some(file) = dialog.pick_file() {
                self.add_lut(&file);
            }
        }
        section(ui, t("مؤثرات", "Effects"), true, |ui| {
            hint(ui, t("تُضاف فوق بعضها، وتُضبط من لوحة الخصائص", "These add up. Adjust them in the inspector"));
            let list = catalog::effects();
            let mut add = None;
            grid(ui, list.len(), 84.0, 78.0, |ui, i, rect, response| {
                let (effect, name) = &list[i];
                let picture = self.thumbs.effect(ui.ctx(), &format!("one{i}"), std::slice::from_ref(effect));
                let same = |e: &Effect| std::mem::discriminant(e) == std::mem::discriminant(effect);
                card(ui, rect, &response, picture, name, current.iter().any(same));
                if response.clicked() {
                    add = Some(effect.clone());
                }
            });
            if let Some(effect) = add {
                if self.need_selection(&chosen) {
                    let commands = chosen.iter().filter_map(|id| {
                        let mut effects = self.project.layer(*id)?.effects.clone();
                        effects.push(effect.clone());
                        Some(Command::SetEffects { id: *id, effects })
                    });
                    let commands = commands.collect();
                    self.change_all(commands);
                    self.inspector.tab = super::inspector::Tab::Effects;
                }
            }
        });
    }

    fn templates_section(&mut self, ui: &mut Ui) {
        title(ui, t("القوالب", "Templates"));
        let groups = catalog::template_groups();
        let mut names: Vec<(usize, &str)> = groups.iter().enumerate().map(|(i, g)| (i, g.0)).collect();
        names.push((groups.len(), t("قوالبي", "Mine")));
        segmented(ui, &mut self.library.group, &names);
        if self.library.group >= groups.len() {
            return self.own_templates(ui);
        }
        let slides = self.library.group == groups.len() - 1;
        hint(ui, t("اكتب العنوان ثم اختر التصميم", "Type the title, then pick a design"));
        let options = super::edit::Options { hint: t("العنوان", "Title"), ..Default::default() };
        self.fields.show(ui, Id::unique("template title"), &mut self.library.title, options);
        if slides {
            hint(ui, t("كل شريحة تُضاف في صفحة جديدة", "Each slide is added as a new page"));
            let about = Tip(
                t("عرض تقديمي كامل", "Whole presentation"),
                t("يضيف الشرائح الخمس لتكتب فوقها", "Adds all five slides for you to write over"),
                "",
            );
            let width = ui.available_width();
            if button(ui, Some(icons::PAGES), about.0, true, width, about).clicked() {
                self.add_slides(groups[3].1);
            }
        } else {
            let places =
                [(false, t("أضف عند المؤشر", "Add at playhead")), (true, t("استبدل ما هنا", "Replace all here"))];
            segmented(ui, &mut self.library.whole_project, &places);
        }
        let group = groups[self.library.group].1;
        let mut add = None;
        grid(ui, group.len(), 118.0, 92.0, |ui, i, rect, response| {
            let name = group[i];
            let (words, example) = catalog::template(name);
            let key = format!("template:{name}:{}", rtl());
            let picture = self.thumbs.design(ui.ctx(), &key, 2.4, response.hovered(), || {
                let mut p = Project { width: 640, height: 360, ..Project::default() };
                let template =
                    Command::Template { name: name.into(), title: example.into(), at: None, more: Vec::new() };
                let _ = apply(&mut p, template);
                p
            });
            card(ui, rect, &response, picture, words, false);
            if response.clicked() {
                add = Some(name);
            }
        });
        let Some(name) = add else { return };
        if slides {
            return self.add_slides(&[name]);
        }
        let at = (!self.library.whole_project).then_some(self.time);
        let title = self.template_title(name);
        self.change(Command::Template { name: name.into(), title, at, more: Vec::new() });
        self.selected.clear();
        // To where all of it has come in.
        self.seek((at.unwrap_or(0.0) + 2.4).min(self.project.duration - 0.1));
    }

    /// Designs that the user kept to use again.
    fn own_templates(&mut self, ui: &mut Ui) {
        hint(ui, t("احفظ التصميم المفتوح لتستخدمه في أي مشروع", "Keep the open design to use in any project"));
        let options =
            super::edit::Options { hint: t("اسم القالب", "Name of the template"), ..Default::default() };
        self.fields.show(ui, Id::unique("own template"), &mut self.library.title, options);
        let about = Tip(
            t("احفظ قالبًا", "Keep as a template"),
            t("يحفظ كل الصفحات مع صورها وخطوطها على جهازك", "Keeps every page with its pictures and fonts"),
            "",
        );
        let something = self.project.all_layers().next().is_some();
        let (width, free) = (ui.available_width(), self.work.is_none() && something);
        ui.add_enabled_ui(free, |ui| {
            if button(ui, Some(icons::SAVE), about.0, true, width, about).clicked() {
                let typed = self.library.title.trim();
                let name = if typed.is_empty() { self.project.name.clone() } else { typed.to_string() };
                self.library.title.clear();
                self.keep_template(name, ui.ctx().clone());
            }
        });
        let now = ui.input(|i| i.time);
        if self.library.own.as_ref().is_none_or(|(when, _)| now - when > 2.0) {
            self.library.own = Some((now, own::list()));
        }
        let all = self.library.own.as_ref().map(|o| o.1.clone()).unwrap_or_default();
        if all.is_empty() {
            return hint(ui, t("لا توجد قوالب محفوظة بعد", "Nothing is kept yet"));
        }
        ui.add_space(4.0);
        let places = [(false, t("صفحة جديدة هنا", "New page here")), (true, t("مشروع جديد", "New project"))];
        segmented(ui, &mut self.library.whole_project, &places);
        if let Some(one) = self.library.doomed.clone() {
            notice(ui, RAISED, |ui| {
                label(ui, t("حذف هذا القالب؟", "Delete this template?"), 13.0, TEXT);
                label(ui, &one.name, 12.5, WEAK);
                row(ui, 30.0, |ui| {
                    let about = Tip(t("احذف", "Delete"), t("لا يمكن التراجع عن الحذف", "This cannot be undone"), "");
                    if button(ui, Some(icons::DELETE), about.0, true, 0.0, about).clicked() {
                        if let Err(e) = own::remove(&one) {
                            self.fail(e);
                        }
                        (self.library.doomed, self.library.own) = (None, None);
                    }
                    let no = t("إلغاء", "Cancel");
                    if button(ui, None, no, false, 0.0, Tip(no, "", "")).clicked() {
                        self.library.doomed = None;
                    }
                });
            });
        }
        let mut add = None;
        grid(ui, all.len(), 118.0, 92.0, |ui, i, rect, response| {
            let one = &all[i];
            card(ui, rect, &response, self.thumbs.file(&one.picture, 0.0, 0, 1), &one.name, false);
            let corner = Rect::from_min_size(pos2(rect.max.x - 28.0, rect.min.y + 4.0), vec2(24.0, 24.0));
            if ui.rect_contains_pointer(rect) {
                let away = ui.interact(corner, response.id.with("delete"), Sense::click());
                ui.painter().rect_filled(corner, 6.0, if away.hovered() { HOVER } else { PANEL });
                paint_icon(ui.painter(), corner.center(), icons::DELETE, 14.0, TEXT);
                let away = tip(away, Tip(t("حذف القالب", "Delete the template"), "", ""));
                if away.clicked() {
                    self.library.doomed = Some(one.clone());
                    return;
                }
            }
            if response.clicked() {
                add = Some(one.file.clone());
            }
        });
        let Some(file) = add else { return };
        if self.work.is_some() || self.export.is_some() {
            return self.note(t("انتظر حتى ينتهي العمل الجاري", "Wait for the work in progress"));
        }
        if self.library.whole_project {
            self.unpack(file, ui.ctx().clone());
        } else {
            self.add_own(file, ui.ctx().clone());
        }
    }

    fn template_title(&self, name: &str) -> String {
        let typed = self.library.title.trim();
        if typed.is_empty() { catalog::template(name).1 } else { typed }.to_string()
    }

    /// Adds slides as pages after the open one, which is used for the first of them while it is empty.
    fn add_slides(&mut self, names: &[&str]) {
        let mut commands = Vec::new();
        let first = self.project.layers.is_empty();
        let mut empty = first;
        if empty && self.project.pages.is_empty() {
            commands.push(Command::SetDesign { on: true });
        }
        for (i, name) in names.iter().enumerate() {
            if !std::mem::take(&mut empty) {
                commands.push(Command::AddPage { name: None });
            }
            // What was typed is the title of the presentation, not of every slide in it.
            let title = if i == 0 { self.template_title(name) } else { catalog::template(name).1.to_string() };
            commands.push(Command::Template { name: name.to_string(), title, at: None, more: Vec::new() });
        }
        if first {
            commands.push(Command::OpenPage { id: self.project.page });
        }
        self.change_all(commands);
        self.selected.clear();
    }
}

fn is_sound(path: &str) -> bool {
    media::SOUNDS.contains(&facts::extension(&PathBuf::from(path)).as_str())
}

pub fn file_of(l: &Layer) -> Option<&str> {
    match &l.content {
        Content::Image { path } | Content::Video { path, .. } | Content::Audio { path, .. } => Some(path),
        _ => None,
    }
}

/// A card that appears with a transition or keeps moving.
fn moving(transition: Option<TransitionKind>, motion: Option<MotionKind>) -> Project {
    let mut p = Project { width: 192, height: 112, duration: 1.6, background: "#1c1e26".into(), ..Project::default() };
    let small = motion.is_some();
    let (width, height) = if small { (76.0, 60.0) } else { (150.0, 84.0) };
    let content = Content::Rect { width, height, color: "#ffffff".into(), radius: 10.0 };
    let _ = apply(&mut p, Command::AddLayer { layer: LayerSpec { content, ..LayerSpec::default() } });
    let gradient = Some(Gradient { from: "#ff6a4d".into(), to: "#ffb35c".into(), angle: 45.0 });
    let _ = apply(&mut p, Command::SetGradient { id: 1, gradient });
    let enter = transition.map(|kind| Transition { kind, seconds: 1.2 });
    let _ = apply(&mut p, Command::SetTransitions { id: 1, enter, exit: None });
    let motion = motion.map(|kind| Motion { kind, amount: 0.9, speed: 0.625 });
    let _ = apply(&mut p, Command::SetMotion { id: 1, motion });
    p
}
