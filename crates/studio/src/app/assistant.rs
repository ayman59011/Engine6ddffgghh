//! The chat with Claude, which edits the open project, and the link to Claude Desktop.
use super::lang::{rtl, t};
use super::theme::*;
use super::widgets::*;
use super::{edit, icons, lock, App, Kind};
use crate::chat::{self, Event, Problem, Talk};
use crate::connect::{self, Link};
use eframe::egui::{self, pos2, vec2, Align2, Color32, Id, Rect, Sense, Ui};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver};
use std::sync::{Arc, Mutex};
use studio_core::Project;

enum Item {
    User(String),
    Reply(String),
    Step { icon: char, text: String, ok: Option<bool>, picture: Option<egui::TextureHandle> },
    Problem(Problem),
    Note(&'static str),
}

struct Run {
    events: Receiver<Event>,
    stop: Arc<AtomicBool>,
}

#[derive(Clone, Copy, PartialEq)]
enum Key {
    Missing,
    Checking,
    Ready,
}

pub struct State {
    input: String,
    items: Vec<Item>,
    run: Option<Run>,
    /// What Claude has seen so far; written back by the thread when it ends.
    talk: Arc<Mutex<Talk>>,
    /// The project before the last request, and as that request left it.
    before: Option<Box<Project>>,
    key: Key,
    typed: String,
    checked: Option<Receiver<Result<(), chat::Failure>>>,
    wrong: Option<Problem>,
    link: Link,
}

impl Default for State {
    fn default() -> Self {
        Self {
            input: String::new(),
            items: Vec::new(),
            run: None,
            talk: Arc::default(),
            before: None,
            key: if chat::key::get().is_some() { Key::Ready } else { Key::Missing },
            typed: String::new(),
            checked: None,
            wrong: None,
            link: connect::state(),
        }
    }
}

fn field() -> Id {
    Id::unique("assistant input")
}

fn explain(p: Problem) -> &'static str {
    match p {
        Problem::Key => t(
            "المفتاح غير صحيح أو لا يملك صلاحية. غيّره من الإعدادات",
            "The key is wrong or not allowed. Change it in Settings",
        ),
        Problem::Credit => t(
            "رصيد حساب Claude API لا يكفي. أضف رصيدًا ثم حاول مجددًا",
            "Your Claude API account is out of credit. Add some and try again",
        ),
        Problem::Busy => t("Claude مشغول الآن. حاول بعد دقيقة", "Claude is busy. Try again in a minute"),
        Problem::Offline => {
            t("لا يوجد اتصال بالإنترنت، أو انقطع أثناء الرد", "No internet connection, or it broke during the reply")
        }
        Problem::Model => {
            t("هذا النموذج غير متاح لحسابك. اختر غيره", "This model is not available to you. Pick another")
        }
        Problem::Refused => {
            t("اعتذر Claude عن هذا الطلب. جرّب صياغة أخرى", "Claude declined this request. Try asking differently")
        }
        Problem::Long => {
            t("الطلب كبير على رد واحد. قسّمه إلى خطوات", "That is too much for one reply. Split it into steps")
        }
        Problem::Full => t("المحادثة طويلة جدًا. ابدأ محادثة جديدة", "The conversation is too long. Start a new one"),
        Problem::Turns => {
            t("توقف بعد خطوات كثيرة. اكتب «أكمل» ليتابع", "It stopped after many steps. Say \"go on\" to continue")
        }
        Problem::Stopped => t("أُوقف. ما نُفّذ قبل الإيقاف باقٍ", "Stopped. What was done before stays"),
        Problem::Other => t("حدث خطأ غير متوقع. حاول مجددًا", "Something went wrong. Try again"),
    }
}

fn step(name: &str, args: &serde_json::Value) -> (char, String) {
    let moment = args["t"].as_f64().unwrap_or(0.0);
    let plain = |icon: char, text: &str| (icon, text.to_string());
    match name {
        "get_project" => plain(icons::EYE, t("يقرأ المشروع", "Reading the project")),
        "edit" => {
            let n = args["commands"].as_array().map_or(0, Vec::len);
            let text = match (rtl(), n) {
                (true, 1) => "تعديل واحد".into(),
                (true, 2) => "تعديلان".into(),
                (true, 3..=10) => format!("{n} تعديلات"),
                (true, _) => format!("{n} تعديلًا"),
                (false, 1) => "1 change".into(),
                (false, _) => format!("{n} changes"),
            };
            (icons::PENCIL, text)
        }
        "undo" => plain(icons::UNDO, t("تراجع", "Undo")),
        "redo" => plain(icons::REDO, t("إعادة", "Redo")),
        "preview" => (
            icons::IMAGE,
            if rtl() {
                format!("يعاين عند {moment:.1} ثانية")
            } else {
                format!("Looking at {moment:.1} s")
            },
        ),
        "steady" => plain(icons::VIDEO, t("يثبّت الاهتزاز", "Taking out the shake")),
        "retouch_skin" => plain(icons::USER, t("يجمّل البشرة", "Retouching skin")),
        "cut_out_people" => plain(icons::USER, t("يقصّ الأشخاص", "Cutting out people")),
        "remove_object" => plain(icons::ERASER, t("يحذف عنصرًا", "Removing something")),
        "enlarge" => plain(icons::ZOOM_IN, t("يرفع الدقة", "Raising the resolution")),
        "add_sound" => plain(icons::AUDIO, t("يضيف صوتًا", "Adding a sound")),
        "add_sticker" => plain(icons::SHAPES, t("يضيف ملصقًا", "Adding a sticker")),
        "speak" => plain(icons::MIC, t("ينطق النص", "Reading aloud")),
        "caption_speech" => plain(icons::SUBTITLES, t("يكتب الكلام", "Writing down speech")),
        "track" => plain(icons::TARGET, t("يتتبّع عنصرًا", "Following something")),
        "cut_to_beat" => plain(icons::BEAT, t("يرتّب اللقطات على الإيقاع", "Cutting to the beat")),
        "remove_silences" => plain(icons::CUT_SILENCE, t("يحذف السكتات", "Removing silences")),
        "export" => {
            let file = args["filename"].as_str().unwrap_or("");
            (icons::EXPORT, if rtl() { format!("يصدّر {file}") } else { format!("Exporting {file}") })
        }
        other => (icons::AI, other.to_string()),
    }
}

impl App {
    /// A new conversation, also when another project is opened.
    pub(super) fn forget_chat(&mut self) {
        let a = &mut self.assistant;
        if let Some(run) = a.run.take() {
            run.stop.store(true, Ordering::Relaxed);
        }
        a.items.clear();
        a.before = None;
        a.talk = Arc::default();
    }

    fn model(&self) -> &'static str {
        chat::MODELS.into_iter().find(|m| *m == self.settings.model).unwrap_or(chat::MODELS[0])
    }

    pub(super) fn follow_assistant(&mut self, ctx: &egui::Context) {
        if let Some(result) = self.assistant.checked.as_ref().and_then(|r| r.try_recv().ok()) {
            self.assistant.checked = None;
            let saved = match result {
                Ok(()) => chat::key::set(&self.assistant.typed).map_err(|e| (Problem::Other, e)),
                Err(e) => Err(e),
            };
            match saved {
                Ok(()) => {
                    self.assistant.typed.clear();
                    self.assistant.key = Key::Ready;
                    self.settings.assistant_agreed = true;
                    self.settings.save();
                    self.toast(Kind::Good, t("المفتاح يعمل. ابدأ المحادثة", "The key works. Start chatting"), None);
                }
                Err((problem, text)) => {
                    crate::report::log(&format!("claude key: {text}"));
                    self.assistant.key = Key::Missing;
                    self.assistant.wrong = Some(problem);
                }
            }
        }
        let a = &mut self.assistant;
        let Some(run) = &a.run else { return };
        let mut ended = false;
        while let Ok(event) = run.events.try_recv() {
            match event {
                Event::Text(piece) => match a.items.last_mut() {
                    Some(Item::Reply(text)) => text.push_str(&piece),
                    _ => a.items.push(Item::Reply(piece)),
                },
                Event::Step { name, args } => {
                    let (icon, text) = step(&name, &args);
                    a.items.push(Item::Step { icon, text, ok: None, picture: None });
                }
                Event::Done { ok: good, picture: png } => {
                    if let Some(Item::Step { ok, picture, .. }) = a.items.last_mut() {
                        *ok = Some(good);
                        *picture = png.and_then(|png| image::load_from_memory(&png).ok()).map(|i| {
                            let size = [i.width() as usize, i.height() as usize];
                            let i = egui::ColorImage::from_rgba_unmultiplied(size, &i.into_rgba8());
                            ctx.load_texture("preview", i, egui::TextureOptions::LINEAR)
                        });
                    }
                }
                Event::End(result) => {
                    ended = true;
                    if let Err((problem, text)) = result {
                        if !text.is_empty() {
                            crate::report::log(&format!("claude: {text}"));
                        }
                        a.items.push(Item::Problem(problem));
                    }
                }
            }
        }
        if ended {
            a.run = None;
            self.reload();
        }
    }

    fn ask(&mut self, text: String, ctx: &egui::Context) {
        let text = text.trim().to_string();
        let Some(key) = chat::key::get() else {
            self.assistant.key = Key::Missing;
            return;
        };
        if text.is_empty() || self.assistant.run.is_some() {
            return;
        }
        self.flush();
        self.playing = false;
        let (send, events) = channel();
        let stop = Arc::new(AtomicBool::new(false));
        let state = format!(
            "{text}\n\n<editor_state>selected layers: {:?}, playhead: {:.2} s</editor_state>",
            self.selected, self.time
        );
        let a = &mut self.assistant;
        a.before = Some(Box::new(self.project.clone()));
        a.items.push(Item::User(text));
        a.input.clear();
        a.run = Some(Run { events, stop: stop.clone() });
        let (talk, store, model) = (a.talk.clone(), self.store.clone(), self.model());
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let tell = &mut |e: Event| {
                // Without a window to tell, the work stops by itself through `stop`.
                let _ = send.send(e);
                ctx.request_repaint();
            };
            let mut talk = lock(&talk);
            let earlier = std::mem::take(&mut *talk);
            *talk = chat::send((&key, model), earlier, state, &store, &stop, tell);
        });
    }

    pub(super) fn assistant(&mut self, ui: &mut Ui) {
        if self.assistant.key != Key::Ready {
            egui::ScrollArea::vertical().id_salt("assistant setup").auto_shrink(false).show(ui, |ui| {
                title(ui, t("مساعدك Claude", "Claude, your assistant"));
                label(
                    ui,
                    t(
                        "اكتب ما تريد، وسيبني الفيديو ويعدّله أمامك في هذه النافذة.",
                        "Say what you want, and it builds and edits the video in this window.",
                    ),
                    13.0,
                    WEAK,
                );
                ui.add_space(6.0);
                self.link_page(ui);
                ui.add_space(10.0);
                self.key_page(ui);
            });
            return;
        }
        self.chat_head(ui);
        let busy = self.assistant.run.is_some();
        let full = ui.available_rect_before_wrap();
        let lines = self.assistant.input.matches('\n').count().min(5) as f32;
        let bottom = 122.0 + lines * 24.0;
        let (list, below) = full.split_top_bottom_at_y(full.max.y - bottom);
        ui.scope_builder(egui::UiBuilder::new().max_rect(list), |ui| {
            egui::ScrollArea::vertical().id_salt("chat").auto_shrink(false).stick_to_bottom(true).show(ui, |ui| {
                if self.assistant.items.is_empty() {
                    self.suggestions(ui);
                }
                for item in &self.assistant.items {
                    draw(ui, item);
                }
                if busy {
                    row(ui, 24.0, |ui| {
                        ui.add(egui::Spinner::new().size(15.0).color(ACCENT));
                        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 20.0), Sense::hover());
                        write(ui.painter(), rect, t("يعمل على طلبك", "Working on it"), 12.5, WEAK, Side::Start);
                    });
                } else if self.assistant.before.as_ref().is_some_and(|b| **b != self.project) {
                    let about = Tip(
                        t("تراجع عن الطلب", "Undo the request"),
                        t(
                            "يعيد المشروع كما كان قبل آخر طلب، مع أي تعديل أجريته بعده",
                            "Puts the project back as it was before the last request, your later changes included",
                        ),
                        "",
                    );
                    let (width, text) = (ui.available_width(), t("تراجع عن كل ما فعله", "Undo all it did"));
                    if button(ui, Some(icons::UNDO), text, false, width, about).clicked() {
                        self.take_back();
                    }
                }
                ui.add_space(6.0);
            });
        });
        ui.scope_builder(egui::UiBuilder::new().max_rect(below), |ui| self.chat_input(ui, busy));
    }

    fn take_back(&mut self) {
        self.flush();
        let Some(before) = self.assistant.before.take() else { return };
        match self.store.restore(&before) {
            Ok(()) => {
                let note = t("أُعيد المشروع كما كان قبل الطلب", "The project is as it was before the request");
                self.assistant.items.push(Item::Note(note));
            }
            Err(e) => self.fail(e),
        }
        self.reload();
    }

    fn chat_head(&mut self, ui: &mut Ui) {
        row(ui, 32.0, |ui| {
            let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width() - 72.0, 30.0), Sense::hover());
            write(ui.painter(), rect, "Claude", 15.0, TEXT, Side::Start);
            let new = Tip(
                t("محادثة جديدة", "New conversation"),
                t("ينسى Claude ما سبق", "Claude forgets what came before"),
                "",
            );
            if icon_if(ui, !self.assistant.items.is_empty(), icons::PLUS, new) {
                self.forget_chat();
            }
            let about =
                Tip(t("النموذج", "Model"), t("الأدق أو الأسرع والأرخص", "The most capable, or faster and cheaper"), "");
            let menu = icon_button(ui, icons::SLIDERS, false, about);
            egui::Popup::menu(&menu).show(|ui| {
                let names = [
                    t("Opus، الأدق", "Opus, most capable"),
                    t("Sonnet، متوازن", "Sonnet, balanced"),
                    t("Haiku، الأسرع والأرخص", "Haiku, fastest and cheapest"),
                ];
                for (id, name) in chat::MODELS.into_iter().zip(names) {
                    let mark = if self.model() == id { icons::CHECK } else { ' ' };
                    if menu_item(ui, mark, name, "", self.assistant.run.is_none()) {
                        self.settings.model = id.into();
                        self.settings.save();
                    }
                }
            });
        });
    }

    fn suggestions(&mut self, ui: &mut Ui) {
        label(ui, t("جرّب أن تطلب:", "Try asking:"), 13.0, WEAK);
        let ideas: [&'static str; 4] = if self.project.layers.is_empty() {
            [
                t("اصنع مقدمة متحركة لقناتي", "Make an animated intro for my channel"),
                t("صمّم إعلانًا لمطعم مدته 10 ثوانٍ", "Design a 10 second ad for a restaurant"),
                t("اصنع عدًا تنازليًا من 5 بألوان زاهية", "Make a bright countdown from 5"),
                t("صمّم منشورًا عن اقتباس جميل", "Design a post with a beautiful quote"),
            ]
        } else {
            [
                t("أضف عنوانًا جميلًا في البداية", "Add a beautiful title at the start"),
                t("اجعل الألوان سينمائية", "Make the colours cinematic"),
                t("أضف انتقالات ناعمة بين المقاطع", "Add smooth transitions between the clips"),
                t("احذف السكتات من الكلام", "Remove the silences from the speech"),
            ]
        };
        for text in ideas {
            let about = Tip(text, t("يرسل هذا الطلب إلى Claude", "Sends this request to Claude"), "");
            let width = ui.available_width();
            if button(ui, Some(icons::AI), text, false, width, about).clicked() {
                self.ask(text.to_string(), &ui.ctx().clone());
            }
        }
    }

    fn chat_input(&mut self, ui: &mut Ui, busy: bool) {
        ui.add_space(4.0);
        let options = edit::Options {
            rows: 2, hint: t("اكتب طلبك هنا", "Write your request"), size: 13.5, send: true
        };
        let done = self.fields.show(ui, field(), &mut self.assistant.input, options).done;
        let width = ui.available_width();
        if busy {
            let about = Tip(t("إيقاف", "Stop"), t("يوقف Claude، ويبقى ما نفّذه", "Stops Claude; what it did stays"), "");
            if button(ui, Some(icons::STOP), t("أوقف", "Stop"), false, width, about).clicked() {
                if let Some(run) = &self.assistant.run {
                    run.stop.store(true, Ordering::Relaxed);
                }
            }
            return;
        }
        let about = Tip(t("إرسال", "Send"), t("وShift مع Enter لسطر جديد", "Shift+Enter for a new line"), "Enter");
        let send = button(ui, Some(icons::SEND), t("أرسل", "Send"), true, width, about).clicked();
        if done || send {
            let text = self.assistant.input.clone();
            self.ask(text, &ui.ctx().clone());
        }
        let what = t("طلبك ومحتوى المشروع وصوره تُرسل إلى Claude", "Your request, project and previews go to Claude");
        label(ui, what, 11.0, FAINT);
    }

    /// The API key: what it is for, what is sent, and where it is kept.
    fn key_page(&mut self, ui: &mut Ui) {
        notice(ui, RAISED.gamma_multiply(0.6), |ui| {
            label(ui, t("محادثة داخل التطبيق", "Chat inside the app"), 14.0, TEXT);
            if self.assistant.key == Key::Ready {
                hint(
                    ui,
                    t(
                        "مفتاح Claude محفوظ في مدير بيانات اعتماد ويندوز",
                        "Your Claude key is in Windows Credential Manager",
                    ),
                );
                let about =
                    Tip(t("حذف المفتاح", "Remove key"), t("يمسحه من هذا الجهاز", "Erases it from this computer"), "");
                let width = ui.available_width();
                if button(ui, Some(icons::DELETE), t("احذف المفتاح", "Remove the key"), false, width, about).clicked()
                {
                    match chat::key::set("") {
                        Ok(()) => {
                            self.assistant.key = Key::Missing;
                            self.forget_chat();
                        }
                        Err(e) => self.fail(e),
                    }
                }
                return;
            }
            hint(
                ui,
                t(
                    "تحتاج مفتاح Claude API. الاستخدام مدفوع على حسابك في Claude Console، وهو منفصل عن اشتراك Claude.",
                    "This needs a Claude API key. Use is paid from your Claude Console account, apart from a Claude subscription.",
                ),
            );
            let width = ui.available_width();
            let about =
                Tip(t("الحصول على مفتاح", "Get a key"), t("يفتح موقع Claude Console", "Opens Claude Console"), "");
            if button(ui, Some(icons::LINK), t("احصل على مفتاح", "Get a key"), false, width, about).clicked()
            {
                ui.ctx().open_url(egui::OpenUrl::new_tab("https://platform.claude.com/settings/keys"));
            }
            let typed = egui::TextEdit::singleline(&mut self.assistant.typed)
                .password(true)
                .hint_text("sk-ant-...")
                .margin(egui::Margin::symmetric(10, 7))
                .desired_width(width - 4.0);
            if ui.add(typed).changed() {
                self.assistant.wrong = None;
            }
            if let Some(p) = self.assistant.wrong {
                let text = if p == Problem::Key {
                    t("المفتاح غير صحيح", "The key is wrong")
                } else {
                    explain(p)
                };
                label(ui, text, 12.5, BAD);
            }
            let checking = self.assistant.key == Key::Checking;
            let ready = !checking && !self.assistant.typed.trim().is_empty();
            let about = Tip(
                t("حفظ المفتاح", "Save key"),
                t("يتأكد أنه يعمل ثم يحفظه مشفرًا في ويندوز", "Checks that it works, then keeps it safe in Windows"),
                "",
            );
            let text = if checking {
                t("يتأكد منه", "Checking")
            } else {
                t("موافق، احفظ المفتاح", "Agree and save the key")
            };
            ui.add_enabled_ui(ready, |ui| {
                if button(ui, Some(icons::KEYHOLE), text, true, width, about).clicked() {
                    let (send, receive) = channel();
                    let key = self.assistant.typed.trim().to_string();
                    let (model, ctx) = (self.model(), ui.ctx().clone());
                    std::thread::spawn(move || {
                        let _ = send.send(chat::check(&key, model));
                        ctx.request_repaint();
                    });
                    self.assistant.checked = Some(receive);
                    self.assistant.key = Key::Checking;
                }
            });
            hint(
                ui,
                t(
                    "عند الاستخدام تُرسل رسائلك ومحتوى المشروع وصور المعاينة إلى Claude. ملفاتك الأصلية لا تُرسل.",
                    "Your messages, the project's content and preview pictures are sent to Claude. Your original files are not.",
                ),
            );
        });
    }

    fn link_page(&mut self, ui: &mut Ui) {
        notice(ui, RAISED.gamma_multiply(0.6), |ui| {
            label(ui, t("تطبيق Claude على جهازك", "The Claude app on your computer"), 14.0, TEXT);
            let width = ui.available_width();
            match self.assistant.link {
                Link::Missing => {
                    hint(
                        ui,
                        t(
                            "ثبّت تطبيق Claude ليعدّل مشروعك باشتراكك، دون مفتاح.",
                            "Install the Claude app to edit your project with your subscription, without a key.",
                        ),
                    );
                    let about =
                        Tip(t("تنزيل Claude", "Get Claude"), t("يفتح موقع التنزيل", "Opens the download page"), "");
                    if button(ui, Some(icons::DOWNLOAD), t("نزّل Claude", "Get Claude"), false, width, about).clicked()
                    {
                        ui.ctx().open_url(egui::OpenUrl::new_tab("https://claude.com/download"));
                    }
                    let about =
                        Tip(t("تحقق", "Check"), t("يبحث عن تطبيق Claude مجددًا", "Looks for the Claude app again"), "");
                    if button(ui, Some(icons::ROTATE), t("ثبّتّه، تحقق الآن", "Installed, check now"), false, width, about)
                        .clicked()
                    {
                        self.assistant.link = connect::state();
                    }
                }
                Link::Off => {
                    hint(
                        ui,
                        t(
                            "نقرة واحدة، ثم اطلب من تطبيق Claude تعديل المشروع المفتوح هنا. يعمل باشتراكك دون مفتاح.",
                            "One click, then ask the Claude app to edit the project open here. Works with your subscription, no key.",
                        ),
                    );
                    let about = Tip(
                        t("ربط Claude", "Link Claude"),
                        t(
                            "يضيف Motion Studio إلى Claude ولا يغيّر باقي إعداداته",
                            "Adds Motion Studio to Claude and keeps its other settings",
                        ),
                        "",
                    );
                    if button(ui, Some(icons::LINK), t("اربط Claude", "Link Claude"), true, width, about).clicked()
                    {
                        self.set_link(true);
                    }
                }
                Link::On => {
                    label(ui, t("مربوط ✓", "Linked ✓"), 13.0, GOOD);
                    hint(
                        ui,
                        t(
                            "إن كان Claude مفتوحًا فأغلقه من جانب الساعة وافتحه، ثم اطلب منه: «عدّل مشروعي في Motion Studio».",
                            "If Claude is open, quit it from the tray and open it again. Then ask: \"edit my project in Motion Studio\".",
                        ),
                    );
                    let about = Tip(
                        t("فك الربط", "Unlink"),
                        t("يزيل Motion Studio من تطبيق Claude", "Removes Motion Studio from the Claude app"),
                        "",
                    );
                    if button(ui, Some(icons::CLOSE), t("فك الربط", "Unlink"), false, width, about).clicked() {
                        self.set_link(false);
                    }
                }
            }
        });
    }

    fn set_link(&mut self, on: bool) {
        match connect::link(on) {
            Ok(()) if on => self.toast(Kind::Good, t("رُبط Claude", "Claude is linked"), None),
            Ok(()) => self.toast(Kind::Note, t("فُك الربط", "Unlinked"), None),
            Err(e) => self.fail(e),
        }
        self.assistant.link = connect::state();
    }

    /// Both ways to use Claude, for the settings window.
    pub(super) fn claude_settings(&mut self, ui: &mut Ui) {
        self.link_page(ui);
        ui.add_space(4.0);
        self.key_page(ui);
    }
}

fn draw(ui: &mut Ui, item: &Item) {
    let full = ui.available_width();
    match item {
        Item::User(text) => {
            let g = galley(ui.ctx(), text, 13.5, TEXT, full - 20.0);
            let (rect, _) = ui.allocate_exact_size(vec2(full, g.size().y + 14.0), Sense::hover());
            ui.painter().rect_filled(rect, RADIUS, ACCENT_SOFT);
            place(ui.painter(), rect.shrink2(vec2(10.0, 7.0)), g, Side::Start, TEXT);
        }
        Item::Reply(text) => {
            label(ui, text.trim(), 13.5, TEXT);
        }
        Item::Note(text) => {
            label(ui, text, 12.5, WEAK);
        }
        Item::Problem(p) => {
            label(ui, explain(*p), 13.0, if *p == Problem::Stopped { WEAK } else { BAD });
        }
        Item::Step { icon, text, ok, picture } => {
            let (rect, _) = ui.allocate_exact_size(vec2(full, 24.0), Sense::hover());
            let at = |x: f32| pos2(if rtl() { rect.max.x - x } else { rect.min.x + x }, rect.center().y);
            paint_icon(ui.painter(), at(10.0), *icon, 15.0, WEAK);
            write(ui.painter(), rect.shrink2(vec2(26.0, 0.0)), text, 12.5, WEAK, Side::Start);
            let (mark, color) = match ok {
                None => (icons::MORE, WEAK),
                Some(true) => (icons::CHECK, GOOD),
                // Claude reads what went wrong and tries again, so this is no alarm.
                Some(false) => (icons::RESET, KEY),
            };
            paint_icon(ui.painter(), at(full - 10.0), mark, 14.0, color);
            if let Some(p) = picture {
                let size = p.resolution_vec2();
                let k = (full / size.x).min(150.0 / size.y);
                let (rect, _) = ui.allocate_exact_size(vec2(full, size.y * k), Sense::hover());
                let rect = Align2::CENTER_CENTER.align_size_within_rect(size * k, rect);
                let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
                ui.painter().image(p.id(), rect, uv, Color32::WHITE);
            }
        }
    }
    ui.add_space(4.0);
}
