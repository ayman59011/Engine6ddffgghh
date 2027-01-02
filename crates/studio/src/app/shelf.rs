//! Stickers in the shapes section, and ready sounds in the audio section.
use super::lang::{rtl, t};
use super::theme::*;
use super::widgets::*;
use super::{icons, player::Player, App};
use crate::shelf::{self, Feel, Sound};
use eframe::egui::{self, pos2, vec2, Id, Rect, Sense, Ui};
use studio_core::{apply, Command, Content, LayerSpec, Project};
use studio_render::compose::{self, Mood, Wish};

pub struct State {
    search: String,
    /// Which group of stickers is shown.
    group: usize,
    feel: Option<Feel>,
    wish: Wish,
    /// What is being listened to, its key, and its length.
    heard: Option<(Option<Player>, String, f32)>,
}

impl Default for State {
    fn default() -> Self {
        let wish = Wish { mood: Mood::Calm, seconds: 30.0, tempo: Mood::Calm.tempo(), number: 1 };
        Self { search: String::new(), group: 0, feel: None, wish, heard: None }
    }
}

fn mood(m: Mood) -> &'static str {
    match m {
        Mood::Calm => t("هادئ", "Calm"),
        Mood::Happy => t("مرح", "Happy"),
        Mood::Beat => t("إيقاعي", "Beat"),
        Mood::Cinema => t("سينمائي", "Cinema"),
        Mood::Lofi => t("لو-فاي", "Lo-fi"),
    }
}

fn feel(f: Feel) -> &'static str {
    match f {
        Feel::Calm => mood(Mood::Calm),
        Feel::Happy => mood(Mood::Happy),
        Feel::Beat => mood(Mood::Beat),
        Feel::Cinema => mood(Mood::Cinema),
        Feel::Sad => t("حزين", "Sad"),
    }
}

fn effect(name: &str) -> &'static str {
    match name {
        "click" => t("نقرة", "Click"),
        "pop" => t("فقاعة", "Pop"),
        "ding" => t("رنّة", "Ding"),
        "bell" => t("جرس", "Bell"),
        "whoosh" => t("مرور سريع", "Whoosh"),
        "swipe" => t("سحبة", "Swipe"),
        "rise" => t("تصاعد", "Rise"),
        "hit" => t("ضربة", "Hit"),
        "error" => t("خطأ", "Error"),
        "success" => t("نجاح", "Success"),
        "key" => t("مفتاح كتابة", "Key press"),
        "shutter" => t("كاميرا", "Camera"),
        "heart" => t("نبض قلب", "Heartbeat"),
        _ => t("عملة", "Coin"),
    }
}

/// A name with a button to hear it and one to add it. Gives which were clicked.
fn line(ui: &mut Ui, name: &str, more: &str, on: bool) -> (bool, bool) {
    row(ui, 30.0, |ui| {
        let about = if on {
            Tip(t("إيقاف", "Stop"), "", "")
        } else {
            Tip(t("استمع", "Listen"), t("دون إضافته إلى المشروع", "Without adding it to the project"), "")
        };
        let hear = icon_button(ui, if on { icons::STOP } else { icons::PLAY }, on, about).clicked();
        let width = (ui.available_width() - 38.0).max(20.0);
        let (rect, _) = ui.allocate_exact_size(vec2(width, 30.0), Sense::hover());
        let painter = ui.painter().with_clip_rect(rect);
        if more.is_empty() {
            write(&painter, rect, name, 13.0, TEXT, Side::Start);
        } else {
            let half = Rect::from_min_size(rect.min, vec2(width, 16.0));
            write(&painter, half, name, 12.5, TEXT, Side::Start);
            write(&painter, half.translate(vec2(0.0, 14.0)), more, 11.0, WEAK, Side::Start);
        }
        let about = Tip(t("أضف", "Add"), t("يضعه عند المؤشر في الخط الزمني", "Puts it at the playhead"), "");
        (hear, icon_button(ui, icons::PLUS, false, about).clicked())
    })
}

impl App {
    pub(super) fn stickers(&mut self, ui: &mut Ui) {
        let options = super::edit::Options {
            hint: t("ابحث: قلب، سهم…", "Search: heart, arrow…"),
            ..Default::default()
        };
        let state = &mut self.library.shelf;
        self.fields.show(ui, Id::unique("sticker search"), &mut state.search, options);
        let groups = shelf::stickers();
        let shown: Vec<&'static shelf::Sticker> = if state.search.trim().is_empty() {
            let names: Vec<(usize, String)> = groups
                .iter()
                .enumerate()
                .map(|(i, g)| (i, if rtl() { g.arabic.clone() } else { g.english.clone() }))
                .collect();
            choose(ui, t("المجموعة", "Group"), &mut state.group, &names);
            groups.get(state.group).map(|g| g.stickers.iter().collect()).unwrap_or_default()
        } else {
            shelf::search(&state.search)
        };
        if shown.is_empty() {
            hint(ui, t("لا يوجد ملصق بهذا الاسم", "No sticker of that name"));
        }
        let mut add = None;
        grid(ui, shown.len(), 50.0, 54.0, |ui, i, rect, response| {
            let s = shown[i];
            ui.painter().rect_filled(rect, RADIUS, if response.hovered() { HOVER } else { BACK });
            if let Some(picture) = self.thumbs.sticker(&s.name) {
                let side = rect.size().min_elem() - 12.0;
                let place = Rect::from_center_size(rect.center(), vec2(side, side));
                let all = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
                ui.painter().image(picture.id(), place, all, egui::Color32::WHITE);
            }
            if response.clicked() {
                add = Some(s);
            }
            response.on_hover_text(if rtl() { s.words.clone() } else { s.name.replace('-', " ") });
        });
        if let Some(s) = add {
            match shelf::sticker(&self.project, self.store.dir(), &s.name, self.slot()) {
                Ok(mut command) => {
                    if let (true, Command::AddLayer { layer }) = (rtl(), &mut command) {
                        layer.name = Some(s.words.clone());
                    }
                    self.change(command);
                }
                Err(e) => self.fail(e),
            }
        }
    }

    pub(super) fn ready_sounds(&mut self, ui: &mut Ui) {
        // It stops at its end, and when the project plays.
        let over = |h: &(Option<Player>, String, f32)| h.0.as_ref().is_none_or(|p| p.time() > h.2);
        if self.playing || self.library.shelf.heard.as_ref().is_some_and(over) {
            self.library.shelf.heard = None;
        }
        let now = self.library.shelf.heard.as_ref().map(|h| h.1.clone());
        if now.is_some() {
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(200));
        }
        let on = |s: &Sound| now.as_deref() == Some(s.key().as_str());
        let mut asked = None;
        let mut note = |s: Sound, (hear, add): (bool, bool)| {
            if hear || add {
                asked = Some((s, add));
            }
        };
        section(ui, t("موسيقى جاهزة", "Ready music"), false, |ui| {
            hint(
                ui,
                t(
                    "مقطوعات مسجّلة حرة الاستخدام، تُنزَّل عند اختيارها",
                    "Recorded music that is free to use, downloaded when chosen",
                ),
            );
            let kinds =
                [None, Some(Feel::Calm), Some(Feel::Happy), Some(Feel::Beat), Some(Feel::Cinema), Some(Feel::Sad)];
            let kinds = kinds.map(|k| (k, k.map_or(t("الكل", "All"), feel).to_string()));
            choose(ui, t("النوع", "Mood"), &mut self.library.shelf.feel, &kinds);
            for s in shelf::SONGS.iter().filter(|s| self.library.shelf.feel.is_none_or(|f| f == s.feel)) {
                let sound = Sound::Song(s.id);
                let more = format!("{} · {}:{:02} · {}", feel(s.feel), s.seconds / 60, s.seconds % 60, s.artist);
                note(sound, line(ui, s.title, &more, on(&sound)));
            }
        });
        section(ui, t("موسيقى يصنعها التطبيق", "Music made by the app"), false, |ui| {
            hint(
                ui,
                t(
                    "ألحان بسيطة تُصنع على جهازك، بالطول الذي تريده",
                    "Simple tunes made on your computer, as long as you need",
                ),
            );
            let wish = &mut self.library.shelf.wish;
            let before = wish.mood;
            choose(ui, t("النمط", "Style"), &mut wish.mood, &Mood::ALL.map(|m| (m, mood(m).to_string())));
            if before != wish.mood {
                wish.tempo = wish.mood.tempo();
            }
            let usual = wish.mood.tempo();
            number(ui, t("السرعة", "Tempo"), &mut wish.tempo, 50.0..=180.0, usual, "");
            number(ui, t("الثواني", "Seconds"), &mut wish.seconds, 4.0..=300.0, 30.0, "");
            let mut tune = wish.number as f32;
            number(ui, t("رقم اللحن", "Tune"), &mut tune, 1.0..=50.0, 1.0, "");
            // Only whole numbers, so that what is heard is what is added.
            (wish.number, wish.tempo, wish.seconds) = (tune.round() as u32, wish.tempo.round(), wish.seconds.round());
            let sound = Sound::Made(*wish);
            let name = format!("{} {}", mood(wish.mood), wish.number);
            note(sound, line(ui, &name, "", on(&sound)));
        });
        section(ui, t("مؤثرات صوتية", "Sound effects"), false, |ui| {
            for name in compose::EFFECTS {
                let sound = Sound::Effect(name);
                note(sound, line(ui, effect(name), "", on(&sound)));
            }
        });
        if let Some((sound, add)) = asked {
            let same = on(&sound);
            self.library.shelf.heard = None;
            if add || !same {
                self.playing = false;
                self.get_sound(sound, add, ui.ctx().clone());
            }
        }
    }

    /// Plays a sound by itself.
    pub(super) fn hear(&mut self, ready: &shelf::Ready, key: String) {
        let seconds = crate::facts::read(&ready.path).map_or(0.0, |f| f.seconds);
        let mut alone = Project { duration: seconds.clamp(0.1, studio_core::MAX_SECONDS), ..Project::default() };
        let path = ready.path.to_string_lossy().into_owned();
        let content = Content::Audio { path, offset: 0.0, volume: ready.volume };
        let layer = LayerSpec { content, start: Some(0.0), end: Some(alone.duration), ..LayerSpec::default() };
        let played =
            apply(&mut alone, Command::AddLayer { layer }).and_then(|_| Player::start(&alone, self.store.dir(), 0.0));
        match played {
            Ok(player) => self.library.shelf.heard = Some((player, key, alone.duration)),
            Err(e) => self.fail(e),
        }
    }
}
