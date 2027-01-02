//! The window in which a text is written to be read aloud.
use super::lang::{rtl, t};
use super::widgets::*;
use super::{edit, icons, App};
use crate::voice::{self, Wish, LANGUAGES, NAMES};
use eframe::egui::{Id, Ui};

pub struct State {
    pub open: bool,
    /// The text field should take the keyboard.
    pub write: bool,
    text: String,
    /// Empty to go by the letters of the text.
    language: String,
    speed: f32,
    subtitles: bool,
}

impl Default for State {
    fn default() -> Self {
        Self { open: false, write: false, text: String::new(), language: String::new(), speed: 1.0, subtitles: false }
    }
}

impl App {
    pub(super) fn narration_page(&mut self, ui: &mut Ui) {
        let hint_text = t("اكتب ما تريد أن يُقال…", "Write what should be said…");
        let options = edit::Options { rows: 5, hint: hint_text, ..Default::default() };
        let field = Id::unique("narration text");
        // The window is measured before it is shown, and the click that opened it takes the keyboard away.
        if self.narration.write && ui.is_enabled() {
            ui.memory_mut(|m| m.request_focus(field));
            self.narration.write = ui.input(|i| i.pointer.any_click());
        }
        self.fields.show(ui, field, &mut self.narration.text, options);
        hint(
            ui,
            t(
                "ضع نقطة في آخر كل جملة ليكون النطق أوضح. الأرقام تُقرأ كلماتٍ، وكتابتها بالحروف أدقّ",
                "End every sentence with a full stop for clearer speech. Numbers written as words are read best",
            ),
        );
        if !NAMES.contains(&self.settings.voice.as_str()) {
            self.settings.voice = NAMES[0].into();
        }
        let voices: Vec<(String, String)> = NAMES
            .iter()
            .map(|name| {
                let who = if name.starts_with('M') { t("رجل", "Man") } else { t("امرأة", "Woman") };
                (name.to_string(), format!("{who} {}", &name[1..]))
            })
            .collect();
        if choose(ui, t("الصوت", "Voice"), &mut self.settings.voice, &voices) {
            self.settings.save();
        }
        let mut languages = vec![(String::new(), t("حسب النص", "By the text").to_string())];
        languages.extend(LANGUAGES.iter().map(|(code, name)| (code.to_string(), name.to_string())));
        choose(ui, t("اللغة", "Language"), &mut self.narration.language, &languages);
        number(ui, t("السرعة", "Speed"), &mut self.narration.speed, 0.7..=1.5, 1.0, "x");
        switch(ui, t("اكتب الكلام على الفيديو أيضًا", "Also show the words"), &mut self.narration.subtitles);
        let megabytes = voice::to_download(&self.settings.voice);
        if megabytes > 0 {
            let text = if rtl() {
                format!("أول مرة فقط: ينزّل نموذج الصوت ({megabytes} ميغابايت) من huggingface.co، ثم يعمل دون إنترنت")
            } else {
                format!("Only the first time: downloads the voice model ({megabytes} MB) from huggingface.co. After that it works offline")
            };
            hint(ui, &text);
        }
        hint(
            ui,
            t(
                "الصوت مصنوع بالحاسوب (Supertonic 3). اذكر ذلك لمن يسمعه، ولا تستخدمه لانتحال شخص أو خداع أحد",
                "The voice is made by a computer (Supertonic 3). Tell your listeners so, and do not use it to pose as someone or to deceive",
            ),
        );
        ui.add_space(6.0);
        let ready = self.work.is_none() && !self.narration.text.trim().is_empty();
        ui.add_enabled_ui(ready, |ui| {
            let about = Tip(
                t("انطق النص", "Read it aloud"),
                t(
                    "يعمل في الخلفية ثم يضع الصوت عند المؤشر",
                    "Works in the background, then adds the sound at the playhead",
                ),
                "",
            );
            let width = ui.available_width();
            if button(ui, Some(icons::MIC), about.0, true, width, about).clicked() {
                let text = self.narration.text.trim().to_string();
                let chosen = self.narration.language.clone();
                let language = if chosen.is_empty() { voice::guess(&text).into() } else { chosen };
                let wish = Wish { text, language, voice: self.settings.voice.clone(), speed: self.narration.speed };
                self.start_reading(wish, self.narration.subtitles, ui.ctx().clone());
                self.narration.open = false;
            }
        });
    }
}
