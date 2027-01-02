//! Everything about the selected layer, or the project when nothing is selected.
use super::lang::{layer_name, rtl, t};
use super::theme::*;
use super::widgets::*;
use super::{catalog, icons, library, lock, update, App};
use crate::{edited, facts::Facts, files};
use eframe::egui::{self, Id, Ui};
use std::path::Path;
use std::sync::{Arc, OnceLock};
use studio_core::*;

#[derive(Clone, Copy, PartialEq, Default)]
pub enum Tab {
    #[default]
    Basic,
    Motion,
    Effects,
    Shape,
}

#[derive(Default)]
pub struct State {
    pub tab: Tab,
    /// The text field of the selected layer should take the keyboard.
    pub write: bool,
}

impl State {
    /// True once when the field of the selected layer should be written in.
    pub fn wants_to_write(&mut self, ui: &Ui) -> bool {
        // The click that asks for it would take the field's focus away again.
        !ui.input(|i| i.pointer.any_released()) && std::mem::take(&mut self.write)
    }
}

pub fn text_field(id: u64) -> Id {
    Id::unique(("layer text", id))
}

/// Blur behind people, to start with.
const BLUR: f32 = 24.0;

/// What was done to a value that can have keyframes.
enum Turn {
    Key(Key),
    /// The keyframe at this moment was taken away.
    Off(f32),
    /// Another value, and the keyframe that holds it if the value is animated.
    Value(f32, Option<Key>),
}

/// Puts a layer at another distance while its size and place stay as they look.
fn set_apart(p: &Project, l: &Layer, z: f32) -> Vec<Command> {
    let id = l.id;
    let mut moved = l.clone();
    moved.z = Track::fixed(z);
    let at = |t: f32| {
        let (old, new) = (Plane::ground(p, l, t)?, Plane::ground(p, &moved, t)?);
        let place = [l.x.at(t), l.y.at(t)];
        let next = new.to_layer(old.to_canvas(place)?)?;
        Some((next, old.scale_at(place) / new.scale_at(next).max(1e-4)))
    };
    let set = |prop: Prop, value: &dyn Fn(f32, [f32; 2], f32) -> f32| {
        let track = l.track(prop);
        let one = |t: f32, v: f32| at(t).map_or(v, |(place, k)| value(v, place, k));
        if track.keys.is_empty() {
            return Command::Set { id, prop, value: one(l.start, track.value) };
        }
        Command::SetKeyframes { id, prop, keys: track.keys.iter().map(|k| Key { v: one(k.t, k.v), ..*k }).collect() }
    };
    vec![
        set(Prop::Scale, &|v, _, k| v * k),
        set(Prop::X, &|_, place, _| place[0]),
        set(Prop::Y, &|_, place, _| place[1]),
        Command::Set { id, prop: Prop::Z, value: z },
    ]
}

/// A value with the switch for a keyframe in front of it. `unit` is how many times the value what is shown is.
fn key_row(
    ui: &mut Ui,
    track: &Track,
    (now, fps): (f32, u32),
    name: &str,
    (lo, hi, usual): (f32, f32, f32),
    unit: f32,
    sign: &str,
) -> Option<Turn> {
    let here = track.keys.iter().find(|k| (k.t - now).abs() < 0.5 / fps as f32).copied();
    let mut value = track.at(now) * unit;
    row(ui, 26.0, |ui| {
        let about = Tip(
            t("مفتاح حركة", "Keyframe"),
            t(
                "ثبّت القيمة هنا، ثم انتقل إلى وقت آخر وغيّرها لتتحرك بينهما",
                "Fixes the value here. Move in time and change it to animate between the two",
            ),
            "K",
        );
        let icon = icon_sized(ui, icons::KEY, 20.0, here.is_some(), about);
        if track.keys.len() > 1 && here.is_none() {
            // Hollow next to a filled one: the value is between keyframes.
            ui.painter().circle_filled(icon.rect.center(), 2.0, KEY);
        }
        let changed = number(ui, name, &mut value, lo..=hi, usual, sign);
        let fresh = Key { t: now, v: value / unit, ease: Ease::default() };
        if icon.clicked() {
            return Some(here.map_or(Turn::Key(fresh), |k| Turn::Off(k.t)));
        }
        let key = here.map_or(fresh, |k| Key { v: value / unit, ..k });
        changed.then_some(Turn::Value(value / unit, (!track.keys.is_empty()).then_some(key)))
    })
}

/// How long enlarging a clip will take, or that it is too long to begin.
fn time_text(seconds: f32, worth: bool) -> String {
    let minutes = (seconds / 60.0).ceil() as u32;
    let long = match (minutes, rtl()) {
        (..=1, true) => "أقل من دقيقة".to_string(),
        (..=1, false) => "less than a minute".to_string(),
        (..=120, true) => format!("نحو {minutes} دقيقة"),
        (..=120, false) => format!("about {minutes} minutes"),
        (_, true) => format!("نحو {} ساعات", minutes.div_ceil(60)),
        (_, false) => format!("about {} hours", minutes.div_ceil(60)),
    };
    match (worth, rtl()) {
        (true, true) => format!("الوقت المتوقع لهذا المقطع: {long}"),
        (true, false) => format!("Expected time for this clip: {long}"),
        (false, true) => format!("يحتاج هذا المقطع {long} على جهازك. قصّره أولًا"),
        (false, false) => format!("This clip would take {long} on this computer. Cut it shorter first"),
    }
}

impl App {
    pub(super) fn inspector(&mut self, ui: &mut Ui) {
        egui::Frame::new().inner_margin(12.0).show(ui, |ui| {
            let Some(layer) = self.current().cloned() else {
                egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| self.project_page(ui));
                return;
            };
            self.layer_head(ui, &layer);
            let sound = matches!(layer.content, Content::Audio { .. });
            // What is not drawn has a place and a movement only.
            let bare = layer.content == (Content::Control {});
            if bare && !matches!(self.inspector.tab, Tab::Basic | Tab::Motion) {
                self.inspector.tab = Tab::Motion;
            }
            if !sound {
                let tabs = [
                    (Tab::Basic, t("الأساسي", "Basic")),
                    (Tab::Motion, t("الحركة", "Motion")),
                    (Tab::Effects, t("المؤثرات", "Effects")),
                    (Tab::Shape, t("القص", "Crop")),
                ];
                segmented(ui, &mut self.inspector.tab, if bare { &tabs[..2] } else { &tabs });
            }
            let tab = if sound { Tab::Basic } else { self.inspector.tab };
            ui.add_space(4.0);
            egui::ScrollArea::vertical().id_salt(tab as u8).auto_shrink(false).show(ui, |ui| {
                ui.add_enabled_ui(!layer.locked, |ui| match tab {
                    Tab::Basic => self.basic(ui, &layer),
                    Tab::Motion => self.motion(ui, &layer),
                    Tab::Effects => self.effects(ui, &layer),
                    Tab::Shape => self.shape(ui, &layer),
                });
                ui.add_space(16.0);
            });
        });
    }

    fn layer_head(&mut self, ui: &mut Ui, l: &Layer) {
        if self.selected.len() > 1 {
            let n = self.selected.len();
            let text = if rtl() {
                format!("{n} مقاطع محددة، وهذه خصائص آخرها")
            } else {
                format!("{n} selected, showing the last")
            };
            hint(ui, &text);
        }
        row(ui, 36.0, |ui| {
            let (rect, _) = ui.allocate_exact_size(egui::vec2(26.0, 26.0), egui::Sense::hover());
            let (icon, shade) = look_of(&l.content);
            ui.painter().rect_filled(rect, 6, shade);
            paint_icon(ui.painter(), rect.center(), icon, 16.0, TEXT);
            let mut name = layer_name(&l.name);
            let space = ui.available_width() - 64.0;
            ui.allocate_ui(egui::vec2(space, 34.0), |ui| {
                let options = super::edit::Options { size: 13.0, ..Default::default() };
                if self.fields.show(ui, Id::unique(("layer name", l.id)), &mut name, options).changed {
                    let mut c = update(l.id);
                    if let Command::UpdateLayer { name: n, .. } = &mut c {
                        *n = Some(name);
                    }
                    self.change(c);
                }
            });
            let lock =
                Tip(t("قفل", "Lock"), t("يمنع تحريك المقطع أو تغييره بالخطأ", "Keeps the clip from being changed"), "");
            if icon_button(ui, if l.locked { icons::LOCK } else { icons::UNLOCK }, l.locked, lock).clicked() {
                self.flag(l.id, Flags { locked: Some(!l.locked), ..Flags::default() });
            }
        });
        if l.locked {
            hint(ui, t("هذا المقطع مقفل. اضغط القفل لتعديله", "This clip is locked. Click the lock to edit it"));
        }
    }

    pub(super) fn flag(&mut self, id: u64, flags: Flags) {
        self.change(Command::SetFlags { id, flags });
    }

    /// Every font there is, and this one.
    pub(super) fn font_names(&self, now: &String) -> Vec<(String, String)> {
        let (added, installed) = &*lock(&self.fonts);
        let mut all: Vec<String> = FONTS.iter().map(|f| f.to_string()).collect();
        for f in added.iter().chain(installed).chain([now]) {
            if !f.is_empty() && !all.contains(f) {
                all.push(f.clone());
            }
        }
        all.into_iter().map(|f| (f.clone(), f)).collect()
    }

    fn project_page(&mut self, ui: &mut Ui) {
        title(ui, t("المشروع", "Project"));
        hint(ui, t("حدد مقطعًا لترى خصائصه هنا", "Select a clip to see its settings here"));
        ui.add_space(6.0);
        if !self.project.pages.is_empty() {
            let id = self.project.page;
            label(ui, t("اسم الصفحة", "Page name"), 13.0, WEAK);
            let mut name = self.project.page_name.clone();
            let usual = super::pages::name_of(&self.project, id);
            let options = super::edit::Options { hint: &usual, size: 13.0, ..Default::default() };
            if self.fields.show(ui, Id::unique(("page name", id)), &mut name, options).changed {
                self.change(Command::RenamePage { id, name });
            }
            ui.add_space(6.0);
        }
        label(ui, t("المقاس", "Size"), 13.0, WEAK);
        let now = (self.project.width, self.project.height);
        let (video, designs) = (catalog::sizes(), catalog::designs());
        let paper = t("مقاسات التصميم والطباعة", "Design and print sizes");
        // Those for what is being made come first.
        let (first, name, rest): (&[_], _, &[_]) = if self.project.design {
            (&designs, t("مقاسات الفيديو", "Video sizes"), &video)
        } else {
            (&video, paper, &designs)
        };
        let mut pick = size_grid(ui, first, now);
        section(ui, name, false, |ui| pick = pick.or(size_grid(ui, rest, now)));
        if let Some((width, height)) = pick {
            self.change(Command::Resize { width, height });
        }
        let p = self.project.clone();
        let mut canvas = (p.duration, p.fps, p.background.clone());
        let mut changed = false;
        changed |= number(ui, t("الطول", "Length"), &mut canvas.0, 1.0..=MAX_SECONDS, p.duration, "s");
        let rates: Vec<(u32, String)> = [24, 25, 30, 50, 60].map(|f| (f, f.to_string())).to_vec();
        changed |= choose(ui, t("إطار بالثانية", "Frames/s"), &mut canvas.1, &rates);
        changed |= color(ui, t("لون الخلفية", "Background"), &mut canvas.2);
        if changed {
            self.change(Command::SetCanvas {
                name: None,
                width: None,
                height: None,
                fps: Some(canvas.1),
                duration: Some(canvas.0),
                background: Some(canvas.2),
            });
        }
        let end = p.content_end();
        if end > 0.0 && (end - p.duration).abs() > 0.05 {
            let about = Tip(
                t("مطابقة الطول", "Match length"),
                t("يجعل طول الفيديو ينتهي مع آخر مقطع", "Ends the video with its last clip"),
                "",
            );
            let width = ui.available_width();
            let text = t("أنهِ الفيديو عند آخر مقطع", "End at the last clip");
            if button(ui, Some(icons::WIDTH), text, false, width, about).clicked() {
                self.change(files::duration(end));
            }
        }
        self.brand_part(ui);
        self.camera(ui);
    }

    fn basic(&mut self, ui: &mut Ui, l: &Layer) {
        self.content(ui, l);
        if l.is_media() {
            self.media_part(ui, l);
            self.tone(ui, l);
        }
        if matches!(l.content, Content::Video { .. }) && l.freeze.is_none() {
            self.shake(ui, l);
        }
        if matches!(l.content, Content::Video { .. } | Content::Image { .. }) {
            self.enlarge(ui, l);
        }
        if matches!(l.content, Content::Audio { .. }) {
            self.fades(ui, l);
            return;
        }
        section(ui, t("المكان والحجم", "Place and size"), true, |ui| {
            let (w, h) = (self.project.width as f32, self.project.height as f32);
            self.track(ui, l, Prop::X, t("أفقي", "Across"), (-w, w * 2.0, w / 2.0), 1.0, "");
            self.track(ui, l, Prop::Y, t("عمودي", "Down"), (-h, h * 2.0, h / 2.0), 1.0, "");
            self.track(ui, l, Prop::Scale, t("الحجم", "Size"), (0.0, 400.0, 100.0), 100.0, "%");
            self.track(ui, l, Prop::Rotation, t("الدوران", "Turn"), (-180.0, 180.0, 0.0), 1.0, "°");
            self.track(ui, l, Prop::Opacity, t("الشفافية", "Opacity"), (0.0, 100.0, 100.0), 100.0, "%");
            row(ui, 32.0, |ui| {
                let size =
                    self.worker.size_of(l.id).map(|(w, h)| Facts { width: w as u32, height: h as u32, seconds: 0.0 });
                let fit = Tip(t("احتواء", "Fit"), t("يظهر كاملًا داخل الإطار", "Shows all of it inside the frame"), "");
                if icon_button(ui, icons::FRAME, false, fit).clicked() {
                    if let Some(f) = size {
                        self.centre(l.id, files::fit(&self.project, f));
                    }
                }
                let fill = Tip(
                    t("ملء", "Fill"),
                    t("يغطي الإطار كله وقد تُقص أطرافه", "Covers the frame, cutting the edges"),
                    "",
                );
                if icon_button(ui, icons::COVER, false, fill).clicked() {
                    if let Some(f) = size {
                        let (a, b) = (w / f.width.max(1) as f32, h / f.height.max(1) as f32);
                        self.centre(l.id, a.max(b));
                    }
                }
                let flip = Tip(t("قلب أفقي", "Flip sideways"), t("مثل المرآة", "Like a mirror"), "");
                if icon_button(ui, icons::FLIP_H, l.flip_x, flip).clicked() {
                    self.flag(l.id, Flags { flip_x: Some(!l.flip_x), ..Flags::default() });
                }
                let flip = Tip(t("قلب عمودي", "Flip over"), t("الأعلى يصبح أسفل", "Turns it upside down"), "");
                if icon_button(ui, icons::FLIP_V, l.flip_y, flip).clicked() {
                    self.flag(l.id, Flags { flip_y: Some(!l.flip_y), ..Flags::default() });
                }
                separator(ui);
                let up =
                    Tip(t("للأمام", "Forward"), t("يضع صفه فوق الصف الذي يليه", "Puts its row above the next one"), "");
                if icon_button(ui, icons::UP, false, up).clicked() {
                    self.change(Command::MoveRow { id: l.id, by: 1 });
                }
                let down =
                    Tip(t("للخلف", "Back"), t("يضع صفه تحت الصف الذي قبله", "Puts its row below the one under it"), "");
                if icon_button(ui, icons::DOWN, false, down).clicked() {
                    self.change(Command::MoveRow { id: l.id, by: -1 });
                }
            });
            let mut mode = l.blend;
            let modes = catalog::BLENDS.map(|b| (b, catalog::blend(b).to_string()));
            if choose(ui, t("المزج", "Blending"), &mut mode, &modes) {
                let mut c = update(l.id);
                if let Command::UpdateLayer { blend, .. } = &mut c {
                    *blend = Some(mode);
                }
                self.change(c);
            }
        });
        let drawn = !matches!(
            l.content,
            Content::Video { .. }
                | Content::Image { .. }
                | Content::Drawing { .. }
                | Content::Particles(_)
                | Content::Chart(_)
                | Content::Table(_)
                | Content::Qr(_)
                | Content::Control {}
        );
        if drawn {
            self.gradient(ui, l);
        }
        self.outline(ui, l);
        self.fades(ui, l);
    }

    fn centre(&mut self, id: u64, scale: f32) {
        let (mut x, mut y, mut scale) = (self.project.width as f32 / 2.0, self.project.height as f32 / 2.0, scale);
        // In the numbers of a layer that goes along with another one, the middle is elsewhere.
        let linked = self.project.layer(id).filter(|l| l.parent.is_some());
        if let Some(g) = linked.and_then(|l| Plane::ground(&self.project, l, self.time)) {
            if let Some(at) = g.to_layer([x, y]) {
                scale /= g.scale_at(at).max(1e-3);
                [x, y] = at;
            }
        }
        let set = |prop, value| Command::Set { id, prop, value };
        self.change_all(vec![set(Prop::X, x), set(Prop::Y, y), set(Prop::Scale, scale)]);
    }

    /// A number that can move in time. The diamond adds or removes a keyframe at the playhead.
    fn track(
        &mut self,
        ui: &mut Ui,
        l: &Layer,
        prop: Prop,
        name: &str,
        limits: (f32, f32, f32),
        unit: f32,
        sign: &str,
    ) {
        let (id, now) = (l.id, self.time);
        let command = match key_row(ui, l.track(prop), (now, self.project.fps), name, limits, unit, sign) {
            None => return,
            Some(Turn::Off(t)) => Command::RemoveKeyframe { id, prop, t },
            Some(Turn::Key(k)) => Command::Keyframe { id, prop, t: k.t, value: k.v, ease: k.ease },
            Some(Turn::Value(value, key)) => match (super::shift_path(l, prop, now, value), key) {
                (Some(whole), _) => whole,
                (None, None) => Command::Set { id, prop, value },
                (None, Some(k)) => Command::Keyframe { id, prop, t: k.t, value, ease: k.ease },
            },
        };
        self.change(command);
    }

    /// The layer that this one goes along with.
    fn link(&mut self, ui: &mut Ui, l: &Layer) {
        let p = &self.project;
        let fits = |q: &&Layer| {
            let sound = matches!(q.content, Content::Audio { .. });
            !sound && q.id != l.id && !p.parents(q).iter().any(|o| o.id == l.id)
        };
        // The uppermost rows first, as on the timeline.
        let others = p.layers.iter().rev().filter(fits).map(|q| (q.id, layer_name(&q.name)));
        let options: Vec<(u64, String)> = [(0, t("بلا", "None").to_string())].into_iter().chain(others).collect();
        section(ui, t("الارتباط بطبقة", "Link to a layer"), l.parent.is_some(), |ui| {
            let about = t(
                "يتحرك هذا المقطع ويدور ويكبر مع الطبقة التي تختارها، وتبقى حركته الخاصة",
                "This clip moves, turns and grows with the layer you choose, and keeps its own movement",
            );
            hint(ui, about);
            let before = l.parent.as_ref().map_or(0, |q| q.layer);
            let (mut parent, mut fade) = (before, l.parent.as_ref().is_some_and(|q| q.fade));
            let mut changed = choose(ui, t("يتبع", "Goes with"), &mut parent, &options);
            if before != 0 {
                changed |= switch(ui, t("يأخذ شفافيتها أيضًا", "Fades with it too"), &mut fade);
            }
            if changed {
                let parent = Some(parent).filter(|q| *q != 0);
                self.change(Command::SetParent { id: l.id, parent, t: self.time, fade });
            }
            if before == 0 {
                let about = Tip(
                    t("طبقة تحكم جديدة", "New control layer"),
                    t(
                        "طبقة لا تُرسم، تحرّك كل ما يرتبط بها معًا",
                        "A layer that is not drawn and moves everything linked to it",
                    ),
                    "",
                );
                let width = ui.available_width();
                if button(ui, Some(icons::PLUS), about.0, false, width, about).clicked() {
                    self.control();
                }
            }
        });
    }

    fn depth(&mut self, ui: &mut Ui, l: &Layer) {
        let used = Prop::DEPTH.iter().any(|p| *l.track(*p) != Track::fixed(0.0)) || l.pinned;
        section(ui, t("العمق", "Depth"), used || self.project.camera.is_some(), |ui| {
            hint(
                ui,
                t(
                    "البعيد يتحرك أقل من القريب عندما تتحرك الكاميرا. الكاميرا في صفحة المشروع",
                    "Far clips move less than near ones with the camera, which is on the project page",
                ),
            );
            let usual = studio_core::space::distance(self.project.width, self.project.height);
            let now = l.z.at(self.time) / usual;
            let steps = [(0.8, t("بعيد", "Far")), (0.0, t("عادي", "Usual")), (-0.35, t("قريب", "Near"))];
            let mut step = steps.iter().map(|s| s.0).find(|z| (z - now).abs() < 0.01).unwrap_or(f32::NAN);
            if segmented(ui, &mut step, &steps) {
                let commands = set_apart(&self.project, l, step * usual);
                self.change_all(commands);
            }
            self.track(ui, l, Prop::Z, t("البعد", "Distance"), (-80.0, 300.0, 0.0), 100.0 / usual, "%");
            self.track(ui, l, Prop::TiltY, t("ميل أفقي", "Turn sideways"), (-80.0, 80.0, 0.0), 1.0, "°");
            self.track(ui, l, Prop::TiltX, t("ميل عمودي", "Lean back"), (-80.0, 80.0, 0.0), 1.0, "°");
            let mut pinned = l.pinned;
            if switch(ui, t("ثابت على الشاشة", "Stays on the screen"), &mut pinned) {
                self.flag(l.id, Flags { pinned: Some(pinned), ..Flags::default() });
            }
            hint(ui, t("للعناوين: لا تحرّكها الكاميرا", "For titles: the camera does not move it"));
        });
    }

    fn camera(&mut self, ui: &mut Ui) {
        section(ui, t("الكاميرا", "Camera"), true, |ui| {
            let Some(camera) = self.project.camera.clone() else {
                hint(
                    ui,
                    t(
                        "حركة جاهزة للفيديو كله. غيّر «العمق» في صفحة الحركة لكل مقطع ليظهر البعد بينها",
                        "A ready movement for the whole video. Set Depth on each clip's Motion page to set them apart",
                    ),
                );
                return self.shots(ui);
            };
            self.shots(ui);
            let wide = self.project.width.max(self.project.height) as f32;
            let rows = [
                (CameraProp::Zoom, t("القرب", "Closeness"), (10.0, 400.0, 100.0), 100.0, "%"),
                (CameraProp::X, t("يمين ويسار", "Left and right"), (-50.0, 50.0, 0.0), 100.0 / wide, "%"),
                (CameraProp::Y, t("أعلى وأسفل", "Up and down"), (-50.0, 50.0, 0.0), 100.0 / wide, "%"),
                (CameraProp::Turn, t("التفاف أفقي", "Turn sideways"), (-60.0, 60.0, 0.0), 1.0, "°"),
                (CameraProp::Tilt, t("التفاف عمودي", "Turn up and down"), (-60.0, 60.0, 0.0), 1.0, "°"),
                (CameraProp::Roll, t("إمالة", "Roll"), (-180.0, 180.0, 0.0), 1.0, "°"),
            ];
            for (prop, name, limits, unit, sign) in rows {
                let at = (self.time, self.project.fps);
                let Some(turn) = key_row(ui, camera.track(prop), at, name, limits, unit, sign) else { continue };
                let mut next = camera.clone();
                let command = match turn {
                    Turn::Key(k) | Turn::Value(_, Some(k)) => {
                        Command::CameraKeyframe { prop, t: k.t, value: k.v, ease: k.ease }
                    }
                    Turn::Off(t) => {
                        next.track_mut(prop).keys.retain(|k| (k.t - t).abs() > 1e-3);
                        Command::SetCamera { camera: Some(next) }
                    }
                    Turn::Value(value, None) => {
                        *next.track_mut(prop) = Track::fixed(value);
                        Command::SetCamera { camera: Some(next) }
                    }
                };
                self.change(command);
            }
            let about = Tip(
                t("إزالة الكاميرا", "Remove the camera"),
                t("يعود الفيديو كما كان. عمق المقاطع يبقى", "The video is as before. The clips keep their depth"),
                "",
            );
            let width = ui.available_width();
            if button(ui, Some(icons::DELETE), t("أزل الكاميرا", "Remove the camera"), false, width, about).clicked()
            {
                self.change(Command::SetCamera { camera: None });
            }
        });
    }

    fn shots(&mut self, ui: &mut Ui) {
        let all = catalog::shots();
        let mut pick = None;
        grid(ui, all.len(), 110.0, 88.0, |ui, i, rect, response| {
            let (shot, name) = all[i];
            let playing = response.hovered();
            let key = format!("shot:{shot:?}");
            let picture = self.thumbs.design(ui.ctx(), &key, 2.2, playing, || catalog::scene(shot));
            card(ui, rect, &response, picture, name, false);
            if response.clicked() {
                pick = Some(shot);
            }
        });
        if let Some(shot) = pick {
            let camera = catalog::camera(shot, &self.project);
            self.change(Command::SetCamera { camera: Some(camera) });
        }
    }

    fn content(&mut self, ui: &mut Ui, l: &Layer) {
        let mut content = l.content.clone();
        let side = self.project.width.max(self.project.height) as f32;
        let mut changed = false;
        let mut new_fonts = Vec::new();
        match &mut content {
            Content::Text { text, size, color: shade, font } => {
                let options =
                    super::edit::Options {
                        rows: 2, hint: t("اكتب النص هنا", "Write here"), size: 15.0, send: false
                    };
                let id = text_field(l.id);
                if self.inspector.wants_to_write(ui) {
                    ui.memory_mut(|m| m.request_focus(id));
                }
                changed |= self.fields.show(ui, id, text, options).changed;
                let fonts = self.font_names(font);
                if font.is_empty() {
                    *font = "Cairo".into();
                }
                changed |= choose(ui, t("الخط", "Font"), font, &fonts);
                let about = Tip(
                    t("إضافة خط", "Add a font"),
                    t(
                        "اختر ملف TTF أو OTF. يبقى متاحًا في كل مشاريعك",
                        "Pick a TTF or OTF file. It stays for all your projects",
                    ),
                    "",
                );
                let (width, name) = (ui.available_width(), t("أضف خطًا من ملف", "Add a font file"));
                if button(ui, Some(icons::PLUS), name, false, width, about).clicked() {
                    let dialog = rfd::FileDialog::new().add_filter(t("خطوط", "Fonts"), &studio_render::fonts::KINDS);
                    new_fonts = dialog.pick_files().unwrap_or_default();
                }
                changed |= number(ui, t("حجم الخط", "Font size"), size, 8.0..=side * 0.5, side * 0.06, "");
                changed |= color(ui, t("اللون", "Colour"), shade);
            }
            Content::Rect { width, height, color: shade, radius } => {
                changed |= number(ui, t("العرض", "Width"), width, 2.0..=side * 1.5, side * 0.3, "");
                changed |= number(ui, t("الارتفاع", "Height"), height, 2.0..=side * 1.5, side * 0.2, "");
                changed |= number(ui, t("استدارة الزوايا", "Corners"), radius, 0.0..=side * 0.3, 0.0, "");
                changed |= color(ui, t("اللون", "Colour"), shade);
            }
            Content::Ellipse { width, height, color: shade } | Content::Shape { width, height, color: shade, .. } => {
                changed |= number(ui, t("العرض", "Width"), width, 2.0..=side * 1.5, side * 0.2, "");
                changed |= number(ui, t("الارتفاع", "Height"), height, 2.0..=side * 1.5, side * 0.2, "");
                changed |= color(ui, t("اللون", "Colour"), shade);
            }
            Content::Chart(c) => changed |= self.chart(ui, l.id, c),
            Content::Table(c) => changed |= self.table(ui, l.id, c),
            Content::Qr(c) => changed |= self.code(ui, l.id, c),
            Content::Wave(w) => {
                let kinds = WaveKind::ALL.map(|k| (k, catalog::wave(k).to_string()));
                changed |= choose(ui, t("الشكل", "Look"), &mut w.kind, &kinds);
                changed |= self.which_sound(ui, &mut w.sound);
                changed |= number(ui, t("العرض", "Width"), &mut w.width, 2.0..=side * 1.5, side * 0.5, "");
                changed |= number(ui, t("الارتفاع", "Height"), &mut w.height, 2.0..=side * 1.5, side * 0.2, "");
                changed |= color(ui, t("اللون", "Colour"), &mut w.color);
                if w.kind != WaveKind::Line {
                    let mut count = w.count as f32;
                    if number(ui, t("عدد الأعمدة", "Bars"), &mut count, 4.0..=128.0, 32.0, "") {
                        w.count = count.round() as u32;
                        changed = true;
                    }
                    let mut smooth = w.smooth * 100.0;
                    if number(ui, t("النعومة", "Smoothness"), &mut smooth, 0.0..=100.0, 30.0, "%") {
                        w.smooth = smooth / 100.0;
                        changed = true;
                    }
                }
            }
            Content::Particles(p) => {
                let kinds = ParticleKind::ALL.map(|k| (k, catalog::particle(k).to_string()));
                changed |= choose(ui, t("النوع", "Kind"), &mut p.kind, &kinds);
                let mut amount = p.amount * 100.0;
                if number(ui, t("الكمية", "Amount"), &mut amount, 0.0..=100.0, 40.0, "%") {
                    p.amount = amount / 100.0;
                    changed = true;
                }
                changed |= number(ui, t("السرعة", "Speed"), &mut p.speed, 0.0..=5.0, 1.0, "");
                changed |= number(ui, t("الحجم", "Size"), &mut p.size, 0.1..=5.0, 1.0, "");
                changed |= number(ui, t("الريح", "Wind"), &mut p.wind, -2.0..=2.0, 0.1, "");
                if p.kind != ParticleKind::Confetti {
                    changed |= color(ui, t("اللون", "Colour"), &mut p.color);
                }
                let about = Tip(
                    t("وزّعها من جديد", "Spread again"),
                    t("يغيّر أماكنها ويبقى كل شيء آخر", "Puts them in other places and keeps the rest"),
                    "",
                );
                let width = ui.available_width();
                if button(ui, Some(icons::ROTATE), about.0, false, width, about).clicked() {
                    p.seed = p.seed.wrapping_add(1);
                    changed = true;
                }
            }
            _ => {}
        }
        if changed {
            let mut c = update(l.id);
            if let Command::UpdateLayer { content: slot, .. } = &mut c {
                *slot = Some(content);
            }
            self.change(c);
        }
        self.add_fonts(&new_fonts);
        if matches!(l.content, Content::Text { .. }) {
            self.text_style(ui, l);
            self.text_path(ui, l);
        }
    }

    /// Chooses the sound that something follows. True if it changed.
    fn which_sound(&self, ui: &mut Ui, sound: &mut u64) -> bool {
        let sounds = self.project.layers.iter().filter(|l| l.is_media());
        let mut all = vec![(0, t("كل ما يُسمع", "All that is heard").to_string())];
        all.extend(sounds.map(|l| (l.id, layer_name(&l.name))));
        // One that is gone counts as all.
        let mut now = if all.iter().any(|a| a.0 == *sound) { *sound } else { 0 };
        let changed = choose(ui, t("يتبع صوت", "Follows"), &mut now, &all);
        if changed {
            *sound = now;
        }
        changed
    }

    /// Movement with the music.
    fn react(&mut self, ui: &mut Ui, l: &Layer) {
        section(ui, t("تفاعل مع الصوت", "Move with the sound"), l.react.is_some(), |ui| {
            let mut on = l.react.is_some();
            let mut changed = switch(ui, t("يتحرك مع الموسيقى", "Moves with the music"), &mut on);
            let mut r = l.react.clone().unwrap_or_default();
            if !self.project.layers.iter().any(Layer::is_media) {
                hint(ui, t("أضف موسيقى إلى المشروع ليتحرك معها", "Add music to the project for it to move with"));
            } else if !on {
                hint(
                    ui,
                    t("يكبر أو يضيء أو يدور مع ضربات الموسيقى", "Grows, glows or turns with the beat of the music"),
                );
            }
            if on {
                changed |= self.which_sound(ui, &mut r.sound);
                let parts = Part::ALL.map(|p| (p, catalog::part(p).to_string()));
                changed |= choose(ui, t("يتفاعل مع", "Listens to"), &mut r.part, &parts);
                let mut percent = |name, value: &mut f32, (from, to, usual): (f32, f32, f32)| {
                    let mut v = *value * 100.0;
                    if number(ui, name, &mut v, from..=to, usual, "%") {
                        *value = v / 100.0;
                        changed = true;
                    }
                };
                percent(t("يكبر", "Grows"), &mut r.size, (-90.0, 200.0, 25.0));
                percent(t("يخفت عند الهدوء", "Fades when quiet"), &mut r.opacity, (0.0, 100.0, 0.0));
                percent(t("يتوهج", "Glows"), &mut r.glow, (0.0, 200.0, 0.0));
                changed |= number(ui, t("يدور", "Turns"), &mut r.turn, -180.0..=180.0, 0.0, "°");
                let mut smooth = r.smooth * 100.0;
                if number(ui, t("النعومة", "Smoothness"), &mut smooth, 0.0..=100.0, 30.0, "%") {
                    r.smooth = smooth / 100.0;
                    changed = true;
                }
            }
            if changed {
                self.change(Command::SetReact { id: l.id, react: on.then_some(r) });
            }
        });
    }

    /// What a shape turns into, one change at a time: the last one that has begun, or the first.
    fn morphs(&mut self, ui: &mut Ui, l: &Layer) {
        use super::hand::Tool;
        section(ui, t("تحوّل الشكل", "Change of shape"), !l.morphs.is_empty(), |ui| {
            let Some(first) = l.content.figure() else { return };
            let width = ui.available_width();
            let side = self.project.width.max(self.project.height) as f32;
            // Where the whole new shape is seen.
            let last = l.end - 1.0 / self.project.fps as f32;
            let after = |m: &Morph| (m.t + m.seconds).min(last).max(m.t);
            let begun = l.morphs.iter().rposition(|m| m.t <= self.time + 1e-3);
            let shown = begun.unwrap_or(0);
            if l.morphs.len() > 1 {
                let steps: Vec<(usize, String)> = (0..l.morphs.len()).map(|i| (i, (i + 1).to_string())).collect();
                let mut step = shown;
                if choose(ui, t("التحوّل", "Change"), &mut step, &steps) {
                    self.take(Tool::None);
                    self.seek(after(&l.morphs[step]));
                    return;
                }
            }
            let mut add = l.morphs.is_empty();
            if let Some(old) = l.morphs.get(shown) {
                let mut m = old.clone();
                let drawing = self.hand.tool == Tool::Form(shown);
                let mut forms = catalog::forms();
                // Its own corners or points do not make it another shape in the list.
                let kind = std::mem::discriminant::<Form>;
                let own = forms.iter().position(|f| match (&f.0, &m.into) {
                    (Form::Shape { kind: a }, Form::Shape { kind: b }) => a == b,
                    (a, b) => kind(a) == kind(b),
                });
                if let Some(i) = own {
                    forms[i].0 = m.into.clone();
                }
                let before = m.into.clone();
                let mut changed = choose(ui, t("يصير", "Turns into"), &mut m.into, &forms);
                if changed && matches!(&m.into, Form::Drawn { points } if points.is_empty()) {
                    m.into = before;
                    changed = false;
                    self.take(Tool::Form(shown));
                }
                if let Form::Drawn { .. } = m.into {
                    let about = Tip(
                        t("أعد الرسم", "Draw again"),
                        t("ارسم على الصورة شكلًا آخر يتحول إليه", "Draw another shape on the picture"),
                        "",
                    );
                    if button(ui, Some(icons::LASSO), about.0, drawing, width, about).clicked() {
                        self.take(if drawing { Tool::None } else { Tool::Form(shown) });
                    }
                }
                changed |= number(ui, t("العرض", "Width"), &mut m.width, 2.0..=side * 1.5, side * 0.2, "");
                changed |= number(ui, t("الارتفاع", "Height"), &mut m.height, 2.0..=side * 1.5, side * 0.2, "");
                if let Form::Rect { radius } = &mut m.into {
                    changed |= number(ui, t("استدارة الزوايا", "Corners"), radius, 0.0..=side * 0.3, 0.0, "");
                }
                let kept = l.morphs[..=shown].iter().rev().map(|m| &m.color).find(|c| !c.is_empty());
                let mut shade = kept.unwrap_or(&first.color).clone();
                if color(ui, t("اللون", "Colour"), &mut shade) {
                    m.color = shade;
                    changed = true;
                }
                changed |= number(ui, t("المدة", "Takes"), &mut m.seconds, 0.0..=10.0, 1.0, "s");
                let mut eases: Vec<_> = catalog::EASES.iter().map(|e| (*e, catalog::ease(*e).to_string())).collect();
                if matches!(m.ease, Ease::Curve(_)) {
                    eases.push((m.ease, catalog::ease(m.ease).to_string()));
                }
                changed |= choose(ui, t("السرعة", "Speed"), &mut m.ease, &eases);
                let mut morphs = l.morphs.clone();
                morphs[shown] = m;
                let gone = Tip(
                    t("احذف التحوّل", "Remove this change"),
                    t("يبقى الشكل كما كان قبله", "The shape stays as it was before it"),
                    "",
                );
                if button(ui, Some(icons::DELETE), gone.0, false, width, gone).clicked() {
                    self.take(Tool::None);
                    morphs.remove(shown);
                    changed = true;
                }
                if changed {
                    self.change(Command::SetMorphs { id: l.id, morphs });
                    return;
                }
                // Another one from here on, once this one has ended.
                add = begun.is_some() && self.time >= old.t + old.seconds;
                if !add {
                    hint(
                        ui,
                        t(
                            "لتحوّل آخر: انتقل إلى ما بعد نهاية هذا التحوّل",
                            "For another change, move the playhead past the end of this one",
                        ),
                    );
                }
            } else {
                let about = t(
                    "يتحول الشكل تدريجيًا إلى شكل آخر من لحظة خط الوقت",
                    "The shape gradually turns into another, from the playhead on",
                );
                hint(ui, about);
            }
            let about = Tip(
                t("حوّله من هنا", "Change it from here"),
                t(
                    "يبدأ التحوّل عند خط الوقت، ثم تختار شكله وحجمه ولونه",
                    "Begins at the playhead. Then choose what it becomes",
                ),
                "",
            );
            let fits = l.active(self.time) && l.morphs.len() < studio_core::morph::MOST;
            let name = if l.morphs.is_empty() {
                about.0
            } else {
                t("تحوّل آخر من هنا", "Another change from here")
            };
            if add
                && ui
                    .add_enabled_ui(fits, |ui| button(ui, Some(icons::PLUS), name, false, width, about))
                    .inner
                    .clicked()
            {
                let now = l.between(self.time).map_or(first, |b| b.to);
                // Something that it is not yet.
                let star = Form::Shape { kind: ShapeKind::Star };
                let into = if now.form == star { Form::Ellipse } else { star };
                let [width, height] = now.size;
                let seconds = 1.0f32.min((l.end - self.time).max(0.1));
                let mut morphs = l.morphs.clone();
                morphs.push(Morph {
                    t: self.time,
                    seconds,
                    into,
                    width,
                    height,
                    color: String::new(),
                    ease: Ease::default(),
                });
                let seen = morphs.last().map(after);
                self.change(Command::SetMorphs { id: l.id, morphs });
                seen.into_iter().for_each(|t| self.seek(t));
            }
        });
    }

    /// A line for the text to run along.
    fn text_path(&mut self, ui: &mut Ui, l: &Layer) {
        use super::hand::Tool;
        section(ui, t("نص على مسار", "Text on a path"), l.text_path.is_some(), |ui| {
            let drawing = self.hand.tool == Tool::Route;
            let side = self.project.width.min(self.project.height) as f32;
            let before = l.text_path.as_ref().map(|p| p.shape);
            let mut shape = if drawing { Some(PathShape::Drawn) } else { before };
            let mut shapes = vec![(None, t("بلا، مستقيم", "None, straight").to_string())];
            shapes.extend(PathShape::ALL.map(|s| (Some(s), catalog::path(s).to_string())));
            let mut path = l.text_path.clone().unwrap_or(TextPath { size: side * 0.5, ..TextPath::default() });
            if choose(ui, t("المسار", "Path"), &mut shape, &shapes) {
                match shape {
                    Some(PathShape::Drawn) if before != Some(PathShape::Drawn) => {
                        // There is a line once it has been drawn, over the straight text.
                        if before.is_some() {
                            self.change(Command::SetTextPath { id: l.id, path: None });
                        }
                        self.take(Tool::Route);
                    }
                    Some(shape) => {
                        self.take(Tool::None);
                        // A wave as high as a letter or two, and a circle that fills half the picture.
                        let letters = if let Content::Text { size, .. } = l.content { size } else { 60.0 };
                        path.size = if shape == PathShape::Wave { letters * 1.5 } else { side * 0.5 };
                        path.shape = shape;
                        self.change(Command::SetTextPath { id: l.id, path: Some(path) });
                    }
                    None => {
                        self.take(Tool::None);
                        self.change(Command::SetTextPath { id: l.id, path: None });
                    }
                }
                return;
            }
            if l.text_path.is_none() {
                if drawing {
                    hint(ui, t("اضغط واسحب على الصورة لترسم المسار", "Press and drag on the picture to draw the line"));
                } else {
                    hint(
                        ui,
                        t(
                            "ينحني النص كله وتبقى الحروف العربية متصلة",
                            "The whole text bends and joined letters stay joined",
                        ),
                    );
                }
                return;
            }
            let mut changed = false;
            match path.shape {
                PathShape::Arc => {
                    changed |= number(ui, t("الانحناء", "Bend"), &mut path.bend, -360.0..=360.0, 120.0, "°");
                }
                PathShape::Circle => {
                    changed |= number(ui, t("العرض", "Width"), &mut path.size, 20.0..=side * 2.0, side * 0.5, "");
                    changed |= switch(ui, t("من الداخل", "On the inside"), &mut path.flip);
                }
                PathShape::Wave => {
                    changed |= number(ui, t("الارتفاع", "Height"), &mut path.size, 1.0..=side * 0.6, 90.0, "");
                    changed |= number(ui, t("عدد الموجات", "Waves"), &mut path.waves, 0.25..=10.0, 1.5, "");
                    changed |= switch(ui, t("اعكس الموجة", "Flip the wave"), &mut path.flip);
                }
                PathShape::Drawn => {
                    let about = Tip(
                        t("تعديل المسار", "Edit the line"),
                        t(
                            "تظهر نقاط المسار على الصورة لتسحبها",
                            "Shows its points on the picture so you can drag them",
                        ),
                        "",
                    );
                    let text = if drawing {
                        t("إنهاء التعديل", "Done")
                    } else {
                        t("عدّل النقاط", "Edit points")
                    };
                    let width = ui.available_width();
                    if button(ui, Some(icons::POINTS), text, drawing, width, about).clicked() {
                        self.take(if drawing { Tool::None } else { Tool::Route });
                    }
                    changed |= switch(ui, t("من الجهة الأخرى", "On the other side"), &mut path.flip);
                }
            }
            if changed {
                self.change(Command::SetTextPath { id: l.id, path: Some(path) });
            }
            self.track(ui, l, Prop::Along, t("التقدّم", "Along it"), (-100.0, 100.0, 0.0), 100.0, "%");
            hint(ui, t("ضع مفتاحين للتقدّم ليمشي النص على المسار", "Two keyframes of it make the text run along"));
        });
    }

    fn text_style(&mut self, ui: &mut Ui, l: &Layer) {
        let mut s = l.text_style.clone();
        let mut changed = false;
        row(ui, 32.0, |ui| {
            let bold = Tip(t("عريض", "Bold"), t("يجعل الحروف أثخن", "Makes the letters thicker"), "");
            if icon_button(ui, icons::BOLD, s.bold, bold).clicked() {
                s.bold = !s.bold;
                changed = true;
            }
            separator(ui);
            let sides = [
                (Align::Right, icons::ALIGN_R, Tip(t("محاذاة لليمين", "Align right"), "", "")),
                (Align::Center, icons::ALIGN_C, Tip(t("توسيط", "Centre"), "", "")),
                (Align::Left, icons::ALIGN_L, Tip(t("محاذاة لليسار", "Align left"), "", "")),
            ];
            for (align, icon, about) in sides {
                if icon_button(ui, icon, s.align == align, about).clicked() {
                    s.align = align;
                    changed = true;
                }
            }
        });
        changed |= number(ui, t("تباعد الأسطر", "Line spacing"), &mut s.line_height, 0.8..=3.0, 1.7, "");
        let mut board = !s.background.is_empty();
        if switch(ui, t("خلفية خلف النص", "Box behind the text"), &mut board) {
            s.background = if board { "#000000aa".into() } else { String::new() };
            changed = true;
        }
        if board {
            changed |= color(ui, t("لون الخلفية", "Box colour"), &mut s.background);
        }
        let reveals = [
            (Reveal::None, t("دفعة واحدة", "All at once")),
            (Reveal::Letters, t("حرفًا حرفًا", "By letter")),
            (Reveal::Words, t("كلمة كلمة", "By word")),
        ];
        label(ui, t("ظهور النص", "How it appears"), 13.0, WEAK);
        changed |= segmented(ui, &mut s.reveal, &reveals);
        if s.reveal != Reveal::None {
            changed |= number(ui, t("مدة الظهور", "Takes"), &mut s.reveal_seconds, 0.1..=10.0, 1.5, "s");
        }
        if changed {
            self.change(Command::SetTextStyle { id: l.id, text_style: s });
        }
    }

    fn media_part(&mut self, ui: &mut Ui, l: &Layer) {
        section(ui, t("الصوت والسرعة", "Sound and speed"), true, |ui| {
            let mut content = l.content.clone();
            if let Content::Video { volume, .. } | Content::Audio { volume, .. } = &mut content {
                let mut percent = *volume * 100.0;
                if number(ui, t("الصوت", "Volume"), &mut percent, 0.0..=200.0, 100.0, "%") {
                    *volume = percent / 100.0;
                    let mut c = update(l.id);
                    if let Command::UpdateLayer { content: slot, .. } = &mut c {
                        *slot = Some(content);
                    }
                    self.change(c);
                }
            }
            self.track(ui, l, Prop::Volume, t("تدرّج الصوت", "Volume keys"), (0.0, 200.0, 100.0), 100.0, "%");
            let mut speed = l.speed;
            if number(ui, t("السرعة", "Speed"), &mut speed, 0.25..=4.0, 1.0, "x") {
                self.change(Command::SetClip {
                    id: l.id,
                    speed: Some(speed),
                    crop: None,
                    fade_in: None,
                    fade_out: None,
                });
            }
            self.pace(ui, l);
            let mut muted = l.muted;
            if switch(ui, t("كتم الصوت", "Mute"), &mut muted) {
                self.flag(l.id, Flags { muted: Some(muted), ..Flags::default() });
            }
            let set = |denoise, duck| Command::SetSound { id: l.id, denoise, duck };
            let mut percent = l.denoise * 100.0;
            if number(ui, t("إزالة الضجيج", "Less noise"), &mut percent, 0.0..=100.0, 0.0, "%") {
                self.change(set(Some(percent / 100.0), None));
            }
            let mut percent = l.duck * 100.0;
            if number(ui, t("خفض مع الكلام", "Duck"), &mut percent, 0.0..=100.0, 0.0, "%") {
                self.change(set(None, Some(percent / 100.0)));
            }
            let mut reverse = l.reverse;
            if switch(ui, t("تشغيل بالعكس", "Play backwards"), &mut reverse) {
                self.flag(l.id, Flags { reverse: Some(reverse), ..Flags::default() });
            }
            if matches!(l.content, Content::Video { .. }) {
                let about = Tip(
                    t("تجميد", "Freeze"),
                    t("يوقف الصورة ثانيتين عند المؤشر ثم يكمل الفيديو", "Holds the picture for 2 s at the playhead"),
                    "",
                );
                let (width, text) = (ui.available_width(), t("جمّد الصورة هنا", "Freeze here"));
                if button(ui, Some(icons::FREEZE), text, false, width, about).clicked() {
                    self.change(Command::Freeze { id: l.id, t: self.time, seconds: 2.0 });
                }
            }
        });
    }

    fn shake(&mut self, ui: &mut Ui, l: &Layer) {
        section(ui, t("تثبيت الاهتزاز", "Camera shake"), false, |ui| {
            hint(
                ui,
                t(
                    "للفيديو المصوّر باليد. يكبّر الصورة قليلًا ليخفي الحواف",
                    "For hand-held video. Enlarges the picture a little to hide the edges",
                ),
            );
            use studio_render::steady::{LIGHT, STRONG, USUAL};
            let levels = [(LIGHT, t("خفيف", "Light")), (USUAL, t("متوسط", "Medium")), (STRONG, t("قوي", "Strong"))];
            segmented(ui, &mut self.smooth, &levels);
            if l.cutout.is_some() {
                hint(
                    ui,
                    t(
                        "يعيد خلفية الأشخاص، فأزلها مجددًا بعده",
                        "Brings back what is behind people: take it out again after",
                    ),
                );
            }
            let free = self.work.is_none();
            ui.add_enabled_ui(free, |ui| {
                let about = Tip(
                    t("تثبيت", "Steady"),
                    t("يعمل في الخلفية ويبقى ملفك الأصلي كما هو", "Works in the background. Your file is kept"),
                    "",
                );
                let (width, text) = (ui.available_width(), t("ثبّت المقطع", "Steady this clip"));
                if button(ui, Some(icons::VIDEO), text, false, width, about).clicked() {
                    let name = t("يثبّت الفيديو", "Steadying");
                    self.start_work(l.id, edited::Kind::Steady(self.smooth), name, ui.ctx().clone());
                }
            });
        });
    }

    /// Equaliser, pitch and rooms, with ready settings.
    fn tone(&mut self, ui: &mut Ui, l: &Layer) {
        section(ui, t("مؤثرات الصوت", "Sound effects"), false, |ui| {
            let mut tone = l.tone;
            let ready = catalog::tones();
            let mut names: Vec<_> = ready.iter().map(|(name, tone)| (*tone, name.to_string())).collect();
            if !ready.iter().any(|r| r.1 == tone) {
                names.push((tone, t("تعديل خاص", "Your own").to_string()));
            }
            let mut changed = choose(ui, t("نمط جاهز", "Ready"), &mut tone, &names);
            for (name, value, most) in [
                (t("غليظ (باس)", "Bass"), &mut tone.bass, 20.0),
                (t("وسط (الكلام)", "Middle"), &mut tone.middle, 20.0),
                (t("حاد (تريبل)", "Treble"), &mut tone.treble, 20.0),
            ] {
                changed |= number(ui, name, value, -most..=most, 0.0, "dB");
            }
            changed |= number(ui, t("طبقة الصوت", "Pitch"), &mut tone.pitch, -12.0..=12.0, 0.0, "");
            let part = |ui: &mut Ui, name: &str, value: &mut f32| {
                let mut percent = *value * 100.0;
                let moved = number(ui, name, &mut percent, 0.0..=100.0, 0.0, "%");
                if moved {
                    *value = percent / 100.0;
                }
                moved
            };
            changed |= part(ui, t("توحيد العلو", "Even out"), &mut tone.even);
            changed |= part(ui, t("غرفة", "Room"), &mut tone.room);
            changed |= part(ui, t("صدى", "Echo"), &mut tone.echo);
            if tone.echo > 0.0 {
                if tone.echo_every == 0.0 {
                    tone.echo_every = 0.3;
                }
                changed |= number(ui, t("زمن الصدى", "Echo every"), &mut tone.echo_every, 0.05..=2.0, 0.3, "s");
            }
            let voices = [
                (Voice::Plain, t("طبيعي", "Plain")),
                (Voice::Phone, t("هاتف", "Phone")),
                (Voice::Robot, t("روبوت", "Robot")),
            ];
            changed |= segmented(ui, &mut tone.voice, &voices);
            if changed {
                self.change(Command::SetTone { id: l.id, tone });
            }
        });
    }

    /// More pixels for a small picture or video.
    fn enlarge(&mut self, ui: &mut Ui, l: &Layer) {
        use studio_render::enlarge;
        section(ui, t("رفع الدقة", "Higher resolution"), false, |ui| {
            hint(
                ui,
                t(
                    "يجعل الصورة الصغيرة أكبر وأوضح على جهازك. التفاصيل المضافة مُقدَّرة وليست حقيقية، خصوصًا في الوجوه والكتابة",
                    "Makes a small picture larger and clearer, on this computer. The added detail is a guess, not real, above all in faces and writing",
                ),
            );
            let Some(file) = library::file_of(l).map(|p| self.store.dir().join(p)) else { return };
            let Some(f) = self.thumbs.facts(&file).filter(|f| f.width > 0) else { return };
            let video = matches!(l.content, Content::Video { .. });
            segmented(ui, &mut self.larger.by, &[(2, "2×"), (4, "4×")]);
            switch(ui, t("تنظيف آثار الضغط", "Clean compression marks"), &mut self.larger.clean);
            let by = self.larger.by;
            let fits = enlarge::fits(f.width, f.height, by, video);
            let sizes = format!("{}×{} ← {}×{}", f.width * by, f.height * by, f.width, f.height);
            let sizes = if rtl() {
                sizes
            } else {
                format!("{}×{} → {}×{}", f.width, f.height, f.width * by, f.height * by)
            };
            label(ui, &sizes, 12.5, WEAK);
            let mut ready = fits;
            if !fits {
                let text = if video {
                    t(
                        "الناتج أكبر من 4K. جرّب 2× أو فيديو أصغر",
                        "The result is larger than 4K. Try 2× or a smaller video",
                    )
                } else {
                    t("الناتج أكبر من 50 ميغابكسل", "The result is larger than 50 megapixels")
                };
                hint(ui, text);
            } else if video {
                match self.timing(&file, ui.ctx()) {
                    None => {
                        ready = false;
                        hint(ui, t("أقيس سرعة جهازك…", "Measuring this computer…"));
                    }
                    Some(None) => {}
                    Some(Some(timing)) => {
                        let seconds = edited::time_to_enlarge(l, (f.width, f.height, f.seconds), timing);
                        ready = enlarge::worth(seconds);
                        hint(ui, &time_text(seconds, ready));
                    }
                }
            }
            let most = l.scale.keys.iter().map(|k| k.v.abs()).fold(l.scale.value.abs(), f32::max);
            if fits && most <= 1.0 {
                hint(
                    ui,
                    t(
                        "ملفك فيه بكسلات تكفي حجمه الحالي على الإطار. سترى الفرق إذا كبّرته أو صدّرت بدقة أعلى",
                        "The file already has enough pixels for its size here. It helps if you enlarge the layer or export larger",
                    ),
                );
            }
            ui.add_enabled_ui(ready && self.work.is_none(), |ui| {
                let about = Tip(
                    t("رفع الدقة", "Higher resolution"),
                    t(
                        "يعمل في الخلفية. ملفك الأصلي باقٍ، وحجم المقطع على الإطار لا يتغير",
                        "Works in the background. Your file is kept, and the size in the frame stays the same",
                    ),
                    "",
                );
                let (width, text) = (ui.available_width(), t("ارفع الدقة", "Raise the resolution"));
                if button(ui, Some(icons::ZOOM_IN), text, false, width, about).clicked() {
                    let name = t("يرفع الدقة", "Enlarging");
                    self.start_work(l.id, edited::Kind::Larger(self.larger), name, ui.ctx().clone());
                }
            });
        });
    }

    /// What was measured to tell how long a video takes; None while that is still going on.
    fn timing(&mut self, file: &Path, ctx: &egui::Context) -> Option<Option<(f32, f32)>> {
        if let Some(found) = self.timing.get(file) {
            return found.get().copied();
        }
        let found = Arc::new(OnceLock::new());
        self.timing.insert(file.to_path_buf(), found.clone());
        let (file, ctx) = (file.to_path_buf(), ctx.clone());
        std::thread::spawn(move || {
            let speed = studio_render::enlarge::speed().ok();
            let _ = found.set(speed.map(|s| (s, studio_render::enlarge::rate(&file))));
            ctx.request_repaint();
        });
        None
    }

    /// What is behind the people in a picture or video: taken out, or blurred.
    fn people(&mut self, ui: &mut Ui, l: &Layer) {
        let file = library::file_of(l).map(|p| self.store.dir().join(p));
        let facts = file.filter(|_| l.cutout.is_some()).and_then(|f| self.thumbs.facts(&f));
        let short = facts.is_some_and(|f| {
            f.seconds > 0.0 && l.cutout.as_ref().is_some_and(|c| edited::cut_short(l, (c.from, c.to), f.seconds))
        });
        section(ui, t("خلفية الأشخاص", "Behind people"), true, |ui| {
            let Some(before) = &l.cutout else {
                hint(
                    ui,
                    t(
                        "يتعرّف على الأشخاص على جهازك، بلا شاشة خضراء ولا إنترنت. الفيديو يأخذ عدة أضعاف مدته",
                        "Finds the people on this computer, without a green screen or internet. A video takes several times its length",
                    ),
                );
                ui.add_enabled_ui(self.work.is_none(), |ui| {
                    let width = ui.available_width();
                    let out = Tip(
                        t("إزالة الخلفية", "Remove background"),
                        t(
                            "يبقى الأشخاص ويظهر خلفهم ما تحت المقطع",
                            "Keeps the people and shows the layers below behind them",
                        ),
                        "",
                    );
                    let soft = Tip(
                        t("تمويه الخلفية", "Blur background"),
                        t("يبقى الأشخاص واضحين وما خلفهم ضبابيًا", "Keeps the people sharp and blurs the rest"),
                        "",
                    );
                    let mut blur = None;
                    if button(ui, Some(icons::USER), out.0, false, width, out).clicked() {
                        blur = Some(0.0);
                    }
                    if button(ui, Some(icons::EFFECTS), soft.0, false, width, soft).clicked() {
                        blur = Some(BLUR);
                    }
                    if let Some(blur) = blur {
                        let name = t("يقصّ الأشخاص", "Cutting out people");
                        self.start_work(l.id, edited::Kind::People(blur), name, ui.ctx().clone());
                    }
                });
                return;
            };
            if short {
                hint(ui, t("تغيّر المقطع وصار يعرض جزءًا لم يُقصّ", "The clip now shows a part that is not cut out yet"));
                ui.add_enabled_ui(self.work.is_none(), |ui| {
                    let about = Tip(
                        t("إكمال القص", "Cut out the rest"),
                        t("يعيد البحث عن الأشخاص في المقطع كله", "Finds the people again in the whole clip"),
                        "",
                    );
                    let width = ui.available_width();
                    if button(ui, Some(icons::USER), about.0, true, width, about).clicked() {
                        let name = t("يقصّ الأشخاص", "Cutting out people");
                        self.start_work(l.id, edited::Kind::People(before.blur), name, ui.ctx().clone());
                    }
                });
            }
            let mut c = before.clone();
            let mut soft = c.blur >= 2.0;
            let ways = [(false, t("بلا خلفية", "No background")), (true, t("خلفية مموّهة", "Blurred"))];
            if segmented(ui, &mut soft, &ways) {
                c.blur = if soft { BLUR } else { 0.0 };
            }
            if soft {
                number(ui, t("التمويه", "Blur"), &mut c.blur, 2.0..=100.0, BLUR, "");
            }
            let mut edge = c.edge * 100.0;
            if number(ui, t("الحافة", "Edge"), &mut edge, -100.0..=100.0, 0.0, "") {
                c.edge = edge / 100.0;
            }
            if c != *before {
                self.change(Command::SetCutout { id: l.id, cutout: Some(c) });
            }
            let back = Tip(
                t("إرجاع الخلفية", "Put the background back"),
                t("يعيد المقطع كما كان", "Shows the whole clip again"),
                "",
            );
            let width = ui.available_width();
            if button(ui, Some(icons::RESET), back.0, false, width, back).clicked() {
                self.change(Command::SetCutout { id: l.id, cutout: None });
            }
        });
    }

    /// Softer skin on the people in a picture or video.
    fn skin(&mut self, ui: &mut Ui, l: &Layer) {
        let file = library::file_of(l).map(|p| self.store.dir().join(p));
        let facts = file.filter(|_| l.skin.is_some()).and_then(|f| self.thumbs.facts(&f));
        let short = l.skin.as_ref().zip(facts);
        let short = short.is_some_and(|(s, f)| f.seconds > 0.0 && edited::cut_short(l, (s.from, s.to), f.seconds));
        section(ui, t("تجميل البشرة", "Skin retouch"), true, |ui| {
            let name = t("يجد البشرة", "Finding the skin");
            let Some(before) = &l.skin else {
                hint(
                    ui,
                    t(
                        "ينعّم البشرة ويوحّد لونها، وتبقى العينان والشعر وملامح الوجه كما هي. يعمل على جهازك. الفيديو يأخذ عدة أضعاف مدته",
                        "Softens the skin and evens its colour. Eyes, hair and the shape of the face stay. Works on this computer; a video takes several times its length",
                    ),
                );
                ui.add_enabled_ui(self.work.is_none(), |ui| {
                    let about = Tip(
                        t("جمّل البشرة", "Retouch skin"),
                        t(
                            "يبدأ بمقدار خفيف طبيعي، ثم تضبطه كما تريد",
                            "Starts with a light, natural amount that you can adjust",
                        ),
                        "",
                    );
                    let width = ui.available_width();
                    if button(ui, Some(icons::USER), about.0, false, width, about).clicked() {
                        self.start_work(l.id, edited::Kind::Skin, name, ui.ctx().clone());
                    }
                });
                return;
            };
            if short {
                hint(
                    ui,
                    t("تغيّر المقطع وصار يعرض جزءًا لم يُجمّل", "The clip now shows a part that is not retouched yet"),
                );
                ui.add_enabled_ui(self.work.is_none(), |ui| {
                    let about = Tip(
                        t("إكمال التجميل", "Retouch the rest"),
                        t("يعيد البحث عن البشرة في المقطع كله", "Finds the skin again in the whole clip"),
                        "",
                    );
                    let width = ui.available_width();
                    if button(ui, Some(icons::USER), about.0, true, width, about).clicked() {
                        self.start_work(l.id, edited::Kind::Skin, name, ui.ctx().clone());
                    }
                });
            }
            let mut s = before.clone();
            let amounts = [
                (t("التنعيم", "Smooth"), &mut s.smooth, 0.0, studio_core::Skin::smooth()),
                (t("توحيد اللون", "Even colour"), &mut s.even, 0.0, studio_core::Skin::even()),
                (t("الإضاءة", "Light"), &mut s.light, -100.0, studio_core::Skin::light()),
            ];
            for (label, value, least, usual) in amounts {
                let mut v = *value * 100.0;
                if number(ui, label, &mut v, least..=100.0, usual * 100.0, "%") {
                    *value = v / 100.0;
                }
            }
            if s != *before {
                self.change(Command::SetSkin { id: l.id, skin: Some(s) });
            }
            let back =
                Tip(t("إرجاع البشرة", "Put the skin back"), t("يعيد البشرة كما كانت", "Shows the skin as it was"), "");
            let width = ui.available_width();
            if button(ui, Some(icons::RESET), back.0, false, width, back).clicked() {
                self.change(Command::SetSkin { id: l.id, skin: None });
            }
        });
    }

    /// Speed that changes inside the clip, as a graph over the part of the file that plays.
    fn pace(&mut self, ui: &mut Ui, l: &Layer) {
        let (a, b) = (l.source_time(l.start).unwrap_or(0.0), l.source_time(l.end).unwrap_or(0.0));
        if l.freeze.is_some() || (b - a).abs() < 0.3 {
            return;
        }
        // Left is the start of the clip, also when it plays backwards.
        let file = |x: f32| a + (b - a) * x;
        let gap = 0.03 / (b - a).abs();
        let mut points: Vec<[f32; 2]> = Vec::new();
        if !l.pace.is_empty() {
            let inside = l.pace.iter().map(|p| (p.at - a) / (b - a)).filter(|x| *x > gap && *x < 1.0 - gap);
            points = [0.0, 1.0].into_iter().chain(inside).map(|x| [x, pace::speed(&l.pace, file(x))]).collect();
            points.sort_by(|a, b| a[0].total_cmp(&b[0]));
        }
        let before = points.clone();
        let paces = catalog::paces();
        let same = |ready: &[(f32, f32)]| {
            let close = |(p, r): (&[f32; 2], &(f32, f32))| (p[0] - r.0).abs() < 5e-3 && (p[1] - r.1).abs() < 5e-3;
            points.len() == ready.len() && points.iter().zip(ready).all(close)
        };
        const OWN: usize = 99;
        let mut pick = if points.is_empty() { 0 } else { paces.iter().position(|p| same(p.1)).map_or(OWN, |i| i + 1) };
        let mut options = vec![(0, t("ثابتة", "Even").to_string())];
        options.extend(paces.iter().enumerate().map(|(i, p)| (i + 1, p.0.to_string())));
        if pick == OWN {
            options.push((OWN, t("تغيّر خاص", "My own").to_string()));
        }
        if choose(ui, t("تغيّر السرعة", "Speed change"), &mut pick, &options) {
            points = match pick {
                0 => Vec::new(),
                i => paces.get(i - 1).map_or(Vec::new(), |p| p.1.iter().map(|(x, v)| [*x, *v]).collect()),
            };
        }
        if !points.is_empty() && points == before {
            // Every step up is twice as fast.
            let up = |v: f32| (v.log2() + 2.0) / 4.0;
            let shown: Vec<[f32; 2]> = points.iter().map(|p| [p[0], up(p[1])]).collect();
            let curve = |x: f32| up(pace::speed(&l.pace, file(x)));
            let (response, moved) = graph(ui, 96.0, &shown, curve, &[0.25, 0.5, 0.75], false);
            let last = points.len() - 1;
            if let Some((i, [x, y])) = moved {
                let speed = 2f32.powf(y * 4.0 - 2.0);
                points[i][1] = if (speed - 1.0).abs() < 0.06 { 1.0 } else { speed.clamp(0.25, 4.0) };
                if i > 0 && i < last {
                    let (lo, hi) = (points[i - 1][0] + gap, points[i + 1][0] - gap);
                    if lo < hi {
                        points[i][0] = x.clamp(lo, hi);
                    }
                }
            } else if let Some(p) = response.interact_pointer_pos().filter(|_| response.double_clicked()) {
                let x = ((p.x - response.rect.min.x - 9.0) / (response.rect.width() - 18.0)).clamp(0.0, 1.0);
                let reach = 14.0 / response.rect.width();
                match points.iter().position(|q| (q[0] - x).abs() < reach) {
                    Some(i) if i > 0 && i < last => drop(points.remove(i)),
                    Some(_) => {}
                    None if points.len() < pace::MOST => {
                        let i = points.partition_point(|q| q[0] < x);
                        points.insert(i, [x, pace::speed(&l.pace, file(x))]);
                    }
                    None => {}
                }
            }
            tip(
                response,
                Tip(
                    t("منحنى السرعة", "Speed graph"),
                    t(
                        "الأعلى أسرع والأسفل أبطأ. اسحب النقاط، وانقر مرتين لإضافة نقطة أو حذفها",
                        "Higher is faster. Drag the points; double-click to add or remove one",
                    ),
                    "",
                ),
            );
        }
        if points != before {
            let mut all: Vec<Pace> = points.iter().map(|[x, v]| Pace { at: file(*x).max(0.0), speed: *v }).collect();
            all.sort_by(|a, b| a.at.total_cmp(&b.at));
            self.change(Command::SetPace { id: l.id, points: all });
        }
    }

    fn fades(&mut self, ui: &mut Ui, l: &Layer) {
        section(
            ui,
            t("ظهور واختفاء تدريجي", "Fades"),
            matches!(l.content, Content::Audio { .. }),
            |ui| {
                let (mut a, mut b) = (l.fade_in, l.fade_out);
                let changed = number(ui, t("في البداية", "At the start"), &mut a, 0.0..=5.0, 0.0, "s")
                    | number(ui, t("في النهاية", "At the end"), &mut b, 0.0..=5.0, 0.0, "s");
                if changed {
                    let (fade_in, fade_out) = (Some(a), Some(b));
                    self.change(Command::SetClip { id: l.id, speed: None, crop: None, fade_in, fade_out });
                }
            },
        );
    }

    fn gradient(&mut self, ui: &mut Ui, l: &Layer) {
        section(ui, t("تدرّج لوني", "Gradient"), l.gradient.is_some(), |ui| {
            let mut on = l.gradient.is_some();
            let start = Gradient { from: "#ffd25a".into(), to: "#ff4d6d".into(), angle: 90.0 };
            let mut g = l.gradient.clone().unwrap_or(start);
            let mut changed = switch(ui, t("استخدم تدرّجًا", "Use a gradient"), &mut on);
            if on {
                changed |= color(ui, t("من", "From"), &mut g.from);
                changed |= color(ui, t("إلى", "To"), &mut g.to);
                changed |= number(ui, t("الاتجاه", "Direction"), &mut g.angle, 0.0..=360.0, 90.0, "°");
            }
            if changed {
                self.change(Command::SetGradient { id: l.id, gradient: on.then_some(g) });
            }
        });
    }

    fn outline(&mut self, ui: &mut Ui, l: &Layer) {
        section(ui, t("حدود وظل", "Outline and shadow"), false, |ui| {
            let mut s = l.style.clone();
            let changed = number(ui, t("سماكة الحدود", "Outline"), &mut s.outline, 0.0..=60.0, 0.0, "")
                | color(ui, t("لون الحدود", "Outline colour"), &mut s.outline_color)
                | number(ui, t("ظل أفقي", "Shadow across"), &mut s.shadow_x, -100.0..=100.0, 0.0, "")
                | number(ui, t("ظل عمودي", "Shadow down"), &mut s.shadow_y, -100.0..=100.0, 0.0, "")
                | number(ui, t("نعومة الظل", "Shadow blur"), &mut s.shadow_blur, 0.0..=100.0, 0.0, "")
                | color(ui, t("لون الظل", "Shadow colour"), &mut s.shadow_color);
            if changed {
                self.change(Command::SetStyle { id: l.id, style: s });
            }
        });
    }

    fn motion(&mut self, ui: &mut Ui, l: &Layer) {
        if l.follows != 0 {
            section(ui, t("يتبع عنصرًا", "Following something"), true, |ui| {
                hint(
                    ui,
                    t("اسحبه على الصورة لتغيّر مكانه طوال المسار", "Drag it on the picture to move its whole path"),
                );
                let about = Tip(
                    t("فك التتبع", "Stop following"),
                    t(
                        "تبقى مفاتيح الحركة، وتعدّل كل مفتاح وحده",
                        "The keyframes stay, and each can be changed by itself",
                    ),
                    "",
                );
                let width = ui.available_width();
                if button(ui, Some(icons::TARGET), t("فك التتبع", "Stop following"), false, width, about).clicked()
                {
                    self.change(Command::Follow { id: l.id, of: None });
                }
            });
        }
        // On top while it is being set up, where nothing has to be scrolled.
        let (video, marking) =
            (matches!(l.content, Content::Video { .. }), self.hand.tool == super::hand::Tool::Target);
        if video && marking {
            section(ui, t("تتبع عنصر", "Follow something"), true, |ui| self.following(ui, l));
        }
        if l.content == (Content::Control {}) {
            self.link(ui, l);
            self.react(ui, l);
            self.depth(ui, l);
            self.keyframes(ui, l);
            return;
        }
        if l.content.figure().is_some() {
            self.morphs(ui, l);
        }
        section(ui, t("الانتقالات", "Transitions"), true, |ui| {
            let (mut a, mut b) = (l.transition_in, l.transition_out);
            let changed =
                one_transition(ui, t("عند الظهور", "In"), &mut a) | one_transition(ui, t("عند الاختفاء", "Out"), &mut b);
            if changed {
                self.change(Command::SetTransitions { id: l.id, enter: a, exit: b });
            }
        });
        section(ui, t("حركة مستمرة", "Continuous motion"), true, |ui| {
            let mut kind = l.motion.map(|m| m.kind);
            let mut m = l.motion.unwrap_or(Motion { kind: MotionKind::Pulse, amount: 0.5, speed: 1.0 });
            let mut kinds = vec![(None, t("بلا", "None").to_string())];
            kinds.extend(MotionKind::ALL.map(|k| (Some(k), catalog::motion(k).to_string())));
            let mut changed = choose(ui, t("النوع", "Kind"), &mut kind, &kinds);
            if let Some(k) = kind {
                m.kind = k;
                if k != MotionKind::Spin {
                    let mut percent = m.amount * 100.0;
                    changed |= number(ui, t("القوة", "Strength"), &mut percent, 0.0..=100.0, 50.0, "%");
                    m.amount = percent / 100.0;
                }
                changed |= number(ui, t("السرعة", "Speed"), &mut m.speed, 0.05..=5.0, 1.0, "");
            }
            if changed {
                self.change(Command::SetMotion { id: l.id, motion: kind.map(|_| m) });
            }
        });
        if video && !marking {
            section(ui, t("تتبع عنصر", "Follow something"), true, |ui| self.following(ui, l));
        }
        self.react(ui, l);
        self.link(ui, l);
        self.depth(ui, l);
        self.keyframes(ui, l);
    }

    fn keyframes(&mut self, ui: &mut Ui, l: &Layer) {
        section(ui, t("مفاتيح الحركة", "Keyframes"), true, |ui| {
            let count: usize = Prop::ALL.iter().map(|p| l.track(*p).keys.len()).sum();
            if count == 0 {
                hint(
                    ui,
                    t(
                        "لتحريك المقطع: ضع مفتاحًا، انتقل إلى وقت آخر، ثم حرّكه على اللوحة أو غيّر حجمه.",
                        "To animate: add a keyframe, move in time, then move or resize the clip on the canvas.",
                    ),
                );
            }
            let about = Tip(
                t("أضف مفتاحًا", "Add keyframe"),
                t("يثبّت المكان والحجم والدوران والشفافية الآن", "Fixes place, size, turn and opacity now"),
                "K",
            );
            let width = ui.available_width();
            if button(ui, Some(icons::KEY), t("أضف مفتاحًا هنا", "Add keyframe here"), false, width, about).clicked()
            {
                self.add_keys();
            }
            if count == 0 {
                return;
            }
            // The curve that leaves the last keyframe before the playhead.
            let before = |p: Prop| l.track(p).keys.iter().rev().find(|k| k.t <= self.time + 1e-3).copied();
            let mut ease = Prop::ALL.iter().find_map(|p| before(*p)).map_or(Ease::default(), |k| k.ease);
            let mut eases: Vec<_> = catalog::EASES.iter().map(|e| (*e, catalog::ease(*e).to_string())).collect();
            if matches!(ease, Ease::Curve(_)) {
                eases.push((ease, catalog::ease(ease).to_string()));
            }
            let mut changed = choose(ui, t("نوع الحركة", "Curve"), &mut ease, &eases);
            changed |= ease_graph(ui, &mut ease);
            if changed {
                let set = |p: &Prop| {
                    let k = before(*p)?;
                    Some(Command::Keyframe { id: l.id, prop: *p, t: k.t, value: k.v, ease })
                };
                let commands = Prop::ALL.iter().filter_map(set).collect();
                self.change_all(commands);
            }
            let about = Tip(
                t("حذف كل المفاتيح", "Remove all keyframes"),
                t("يبقى المقطع كما هو الآن", "The clip stays as it is now"),
                "",
            );
            if button(ui, Some(icons::DELETE), t("احذف كل المفاتيح", "Remove all keyframes"), false, width, about)
                .clicked()
            {
                let time = self.time;
                let set = |p: &&Prop| !l.track(**p).keys.is_empty();
                let commands = Prop::ALL.iter().filter(set);
                let commands =
                    commands.map(|p| Command::Set { id: l.id, prop: *p, value: l.track(*p).at(time) }).collect();
                self.change_all(commands);
            }
        });
    }

    fn effects(&mut self, ui: &mut Ui, l: &Layer) {
        if matches!(l.content, Content::Video { .. } | Content::Image { .. }) {
            self.skin(ui, l);
        }
        let mut effects = l.effects.clone();
        let mut changed = false;
        if effects.is_empty() {
            hint(ui, t("لا توجد مؤثرات على هذا المقطع", "This clip has no effects"));
        }
        let mut remove = None;
        let mut swap = None;
        for (i, e) in effects.iter_mut().enumerate() {
            notice(ui, RAISED.gamma_multiply(0.6), |ui| {
                row(ui, 24.0, |ui| {
                    let (rect, _) =
                        ui.allocate_exact_size(egui::vec2(ui.available_width() - 60.0, 24.0), egui::Sense::hover());
                    write(ui.painter(), rect, catalog::effect_name(e), 13.5, TEXT, Side::Start);
                    let up = Tip(t("لأعلى", "Earlier"), t("الترتيب يغيّر النتيجة", "The order changes the result"), "");
                    if icon_sized(ui, icons::UP, 24.0, false, up).clicked() && i > 0 {
                        swap = Some(i);
                    }
                    let bin = Tip(t("إزالة المؤثر", "Remove effect"), "", "");
                    if icon_sized(ui, icons::DELETE, 24.0, false, bin).clicked() {
                        remove = Some(i);
                    }
                });
                if let Effect::Tint { color: c, .. } | Effect::ChromaKey { color: c, .. } = e {
                    changed |= color(ui, t("اللون", "Colour"), c);
                }
                if let Effect::Lut { path, .. } = e {
                    hint(ui, &std::path::Path::new(path).file_name().unwrap_or_default().to_string_lossy());
                }
                if let Effect::Curves { all, red, green, blue } = e {
                    changed |= ui.push_id(("curves", i), |ui| colour_curves(ui, [all, red, green, blue])).inner;
                }
                ui.push_id(i, |ui| {
                    for (name, value, lo, hi, usual) in catalog::knobs(e) {
                        changed |= number(ui, name, value, lo..=hi, usual, "");
                    }
                });
            });
        }
        if let Some(i) = swap {
            effects.swap(i, i - 1);
            changed = true;
        }
        if let Some(i) = remove {
            effects.remove(i);
            changed = true;
        }
        if changed {
            self.change(Command::SetEffects { id: l.id, effects });
        }
        let about = Tip(t("المؤثرات", "Effects"), t("يفتح قسم المؤثرات", "Opens the effects section"), "");
        let width = ui.available_width();
        if button(ui, Some(icons::PLUS), t("أضف مؤثرًا", "Add effect"), false, width, about).clicked() {
            self.section = super::Section::Effects;
        }
    }

    fn shape(&mut self, ui: &mut Ui, l: &Layer) {
        if matches!(l.content, Content::Video { .. } | Content::Image { .. }) {
            self.people(ui, l);
        }
        section(ui, t("قناع حر", "Free mask"), true, |ui| self.free_mask(ui, l));
        section(ui, t("الممحاة", "Eraser"), true, |ui| self.eraser(ui, l));
        if matches!(l.content, Content::Image { .. } | Content::Video { .. }) {
            section(ui, t("حذف عنصر", "Remove something"), true, |ui| self.removing(ui, l));
        }
        section(ui, t("قص الأطراف", "Crop"), true, |ui| {
            let mut c = [l.crop.left, l.crop.right, l.crop.top, l.crop.bottom].map(|v| v * 100.0);
            let names =
                [t("من اليسار", "Left"), t("من اليمين", "Right"), t("من الأعلى", "Top"), t("من الأسفل", "Bottom")];
            let mut changed = false;
            for (name, v) in names.iter().zip(&mut c) {
                changed |= number(ui, name, v, 0.0..=90.0, 0.0, "%");
            }
            // The two sides together must leave something.
            let [left, right, top, bottom] = c.map(|v| v / 100.0);
            if changed && left + right <= 0.94 && top + bottom <= 0.94 {
                let crop = Some(Crop { left, top, right, bottom });
                self.change(Command::SetClip { id: l.id, speed: None, crop, fade_in: None, fade_out: None });
            }
        });
        section(ui, t("القناع", "Mask"), l.mask.is_some(), |ui| {
            let mut on = l.mask.is_some();
            let mut m = l.mask.unwrap_or_default();
            hint(ui, t("يُظهر جزءًا من المقطع بشكل مستطيل أو دائرة", "Shows part of the clip inside a box or circle"));
            let mut changed = switch(ui, t("استخدم قناعًا", "Use a mask"), &mut on);
            if on {
                let shapes = [(MaskShape::Rect, t("مستطيل", "Rectangle")), (MaskShape::Ellipse, t("دائرة", "Ellipse"))];
                changed |= segmented(ui, &mut m.shape, &shapes);
                for (name, v, usual) in [
                    (t("أفقي", "Across"), &mut m.x, 50.0),
                    (t("عمودي", "Down"), &mut m.y, 50.0),
                    (t("العرض", "Width"), &mut m.width, 80.0),
                    (t("الارتفاع", "Height"), &mut m.height, 80.0),
                ] {
                    let mut percent = *v * 100.0;
                    if number(ui, name, &mut percent, 0.0..=150.0, usual, "%") {
                        *v = percent / 100.0;
                        changed = true;
                    }
                }
                changed |= number(ui, t("نعومة الحافة", "Soft edge"), &mut m.feather, 0.0..=200.0, 0.0, "");
                if m.shape == MaskShape::Rect {
                    changed |= number(ui, t("استدارة الزوايا", "Corners"), &mut m.radius, 0.0..=500.0, 0.0, "");
                }
                changed |= switch(ui, t("اعكس القناع", "Invert"), &mut m.invert);
            }
            if changed {
                self.change(Command::SetMask { id: l.id, mask: on.then_some(m) });
            }
        });
    }
}

fn one_transition(ui: &mut Ui, name: &str, value: &mut Option<Transition>) -> bool {
    let mut kind = value.map(|t| t.kind);
    let mut seconds = value.map_or(0.6, |t| t.seconds);
    let mut kinds = vec![(None, t("بلا", "None").to_string())];
    kinds.extend(TransitionKind::ALL.map(|k| (Some(k), catalog::transition(k).to_string())));
    let mut changed = choose(ui, name, &mut kind, &kinds);
    if kind.is_some() {
        ui.push_id(name, |ui| changed |= number(ui, t("المدة", "Length"), &mut seconds, 0.05..=5.0, 0.6, "s"));
    }
    *value = kind.map(|kind| Transition { kind, seconds });
    changed
}

/// Icon and colour of a layer by what it holds.
pub fn look_of(c: &Content) -> (char, egui::Color32) {
    let rgb = egui::Color32::from_rgb;
    match c {
        Content::Video { .. } => (icons::VIDEO, rgb(28, 110, 128)),
        Content::Image { .. } => (icons::IMAGE, rgb(66, 96, 165)),
        Content::Audio { .. } => (icons::AUDIO, rgb(36, 117, 78)),
        Content::Text { .. } => (icons::TEXT, rgb(158, 104, 38)),
        Content::Drawing { .. } => (icons::BRUSH, rgb(148, 66, 104)),
        Content::Particles(_) => (icons::PARTICLES, rgb(70, 92, 140)),
        Content::Wave(_) => (icons::AUDIO, rgb(36, 117, 78)),
        Content::Chart(_) => (icons::CHART, rgb(44, 120, 104)),
        Content::Table(_) => (icons::TABLE, rgb(44, 120, 104)),
        Content::Qr(_) => (icons::CODE, rgb(90, 90, 110)),
        Content::Control {} => (icons::LINK, rgb(110, 92, 40)),
        _ => (icons::SHAPES, rgb(112, 78, 160)),
    }
}

/// Curves for all colours and for each one, shown one at a time.
fn colour_curves(ui: &mut Ui, curves: [&mut Curve; 4]) -> bool {
    let id = ui.scope_id().with("which");
    let mut which: usize = ui.data(|d| d.get_temp(id)).unwrap_or(0);
    let names = [(0, t("الكل", "All")), (1, t("أحمر", "Red")), (2, t("أخضر", "Green")), (3, t("أزرق", "Blue"))];
    if segmented(ui, &mut which, &names) {
        ui.data_mut(|d| d.insert_temp(id, which));
    }
    let own = curves.into_iter().nth(which);
    let Some(own) = own else { return false };
    let mut points = if own.is_empty() { vec![[0.0, 0.0], [1.0, 1.0]] } else { own.clone() };
    let last = points.len() - 1;
    let (response, moved) = graph(ui, 150.0, &points, |x| curve::at(own, x), &[0.25, 0.5, 0.75], false);
    let mut changed = false;
    let fresh = id.with("fresh");
    if let Some((i, [x, y])) = moved {
        // A point stays between its neighbours; the ends can move along their sides too.
        let low = if i > 0 { points[i - 1][0] + curve::GAP } else { 0.0 };
        let high = if i < last { points[i + 1][0] - curve::GAP } else { 1.0 };
        points[i] = [x.clamp(low, high.max(low)), y];
        changed = true;
    } else if let Some(p) = response.interact_pointer_pos().filter(|_| response.clicked()) {
        let inner = response.rect.shrink(9.0);
        let x = ((p.x - inner.min.x) / inner.width()).clamp(0.0, 1.0);
        let y = ((inner.max.y - p.y) / inner.height()).clamp(0.0, 1.0);
        let far = |q: &[f32; 2]| ((q[0] - x) * inner.width()).hypot((q[1] - y) * inner.height());
        let now = ui.input(|i| i.time);
        match points.iter().position(|q| far(q) < 16.0) {
            // The second click of a double click that has just added the point leaves it there.
            Some(i) if response.double_clicked() => {
                let added: f64 = ui.data(|d| d.get_temp(fresh)).unwrap_or(0.0);
                if i > 0 && i < last && now - added > 0.6 {
                    points.remove(i);
                    changed = true;
                }
            }
            Some(_) => {}
            None if points.len() < curve::MOST && points.iter().all(|q| (q[0] - x).abs() > curve::GAP) => {
                let i = points.partition_point(|q| q[0] < x);
                points.insert(i, [x, y]);
                ui.data_mut(|d| d.insert_temp(fresh, now));
                changed = true;
            }
            None => {}
        }
    }
    tip(
        response,
        Tip(
            t("منحنى اللون", "Colour curve"),
            t(
                "اليسار للمناطق الداكنة واليمين للفاتحة، والأعلى أفتح. انقر لإضافة نقطة واسحبها، وانقر مرتين على نقطة لحذفها",
                "Dark parts are on the left, bright ones on the right; higher is brighter. Click to add a point and drag it, double-click a point to remove it",
            ),
            "",
        ),
    );
    let about = Tip(t("مستقيم", "Straight"), t("يعيد هذا المنحنى كما كان", "This curve changes nothing again"), "");
    let width = ui.available_width();
    let reset = ui.add_enabled_ui(!own.is_empty(), |ui| {
        button(ui, Some(icons::RESET), t("أعده مستقيمًا", "Make it straight"), false, width, about).clicked()
    });
    if reset.inner {
        own.clear();
        return true;
    }
    if changed {
        *own = points;
    }
    changed
}

/// The movement between two keyframes as a curve with two handles.
fn ease_graph(ui: &mut Ui, ease: &mut Ease) -> bool {
    // Where the handles of a ready curve would be.
    let mut handles = match *ease {
        Ease::Linear | Ease::Hold => [0.25, 0.25, 0.75, 0.75],
        Ease::EaseIn => [0.33, 0.0, 0.67, 0.0],
        Ease::EaseOut => [0.33, 1.0, 0.67, 1.0],
        Ease::EaseInOut => [0.33, 0.0, 0.67, 1.0],
        Ease::Back => [0.34, 1.5, 0.64, 1.0],
        Ease::Curve(h) => h,
    };
    // A little room below the start and above the end, for movements that overshoot.
    let up = |v: f32| (v + 0.5) / 2.0;
    let shown = [[handles[0], up(handles[1])], [handles[2], up(handles[3])]];
    let now = *ease;
    let (response, moved) = graph(ui, 120.0, &shown, |x| up(now.apply(x)), &[up(0.0), up(1.0)], true);
    tip(
        response,
        Tip(
            t("منحنى الحركة", "Motion curve"),
            t(
                "من المفتاح السابق إلى التالي. اسحب المقبضين: كلما كان الخط أشد ميلًا كانت الحركة أسرع",
                "From this keyframe to the next. Drag the two handles: the steeper the line, the faster the move",
            ),
            "",
        ),
    );
    let Some((i, [x, y])) = moved else { return false };
    (handles[i * 2], handles[i * 2 + 1]) = (x, (y * 2.0 - 0.5).clamp(-0.5, 1.5));
    *ease = Ease::Curve(handles);
    true
}

/// Canvas sizes, with the present one marked. Returns another one that was clicked.
fn size_grid(ui: &mut Ui, sizes: &[(u32, u32, &'static str, &str)], now: (u32, u32)) -> Option<(u32, u32)> {
    let mut pick = None;
    grid(ui, sizes.len(), 130.0, 44.0, |ui, i, rect, response| {
        let (w, h, name, _) = sizes[i];
        let on = (w, h) == now;
        let fill = if on {
            ACCENT_SOFT
        } else if response.hovered() {
            HOVER
        } else {
            RAISED
        };
        ui.painter().rect_filled(rect, RADIUS, fill);
        let (top, below) = rect.shrink(4.0).split_top_bottom_at_fraction(0.55);
        write(ui.painter(), top, name, 13.0, if on { ACCENT } else { TEXT }, Side::Center);
        write(ui.painter(), below, &format!("{w}×{h}"), 11.0, WEAK, Side::Center);
        let about = Tip(name, t("يغيّر المقاس ويضبط كل الطبقات عليه", "Changes the size and refits every layer"), "");
        if tip(response, about).clicked() && !on {
            pick = Some((w, h));
        }
    });
    pick
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_layer_set_apart_looks_the_same_at_first() {
        let mut p = Project::default();
        let id = apply(&mut p, Command::AddLayer { layer: LayerSpec::default() }).unwrap().unwrap();
        apply(&mut p, Command::Set { id, prop: Prop::X, value: 300.0 }).unwrap();
        let camera = Some(catalog::camera(catalog::Shot::Orbit, &p));
        apply(&mut p, Command::SetCamera { camera }).unwrap();
        let look = |p: &Project| {
            let plane = Plane::of(p, &p.layers[0], 0.0).unwrap();
            (plane.to_canvas([0.0, 0.0]).unwrap(), plane.scale_at([0.0, 0.0]))
        };
        let before = look(&p);
        for c in set_apart(&p, &p.layers[0].clone(), 900.0) {
            apply(&mut p, c).unwrap();
        }
        let after = look(&p);
        assert!(p.layers[0].z.value == 900.0 && p.layers[0].scale.value > 1.2);
        assert!((0..2).all(|i| (before.0[i] - after.0[i]).abs() < 0.1) && (before.1 / after.1 - 1.0).abs() < 0.01);
    }
}
