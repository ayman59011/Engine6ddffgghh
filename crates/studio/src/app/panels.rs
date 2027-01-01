use super::{worker::Job, App};
use eframe::egui::{self, Color32, DragValue, Slider};
use studio_core::*;

fn hex(c: [u8; 4]) -> String {
    format!("#{:02x}{:02x}{:02x}{:02x}", c[0], c[1], c[2], c[3])
}

fn color_field(ui: &mut egui::Ui, label: &str, color: &mut String) -> bool {
    let c = parse_color(color).unwrap_or([255; 4]);
    let mut value = Color32::from_rgba_unmultiplied(c[0], c[1], c[2], c[3]);
    ui.horizontal(|ui| {
        ui.label(label);
        let changed = ui.color_edit_button_srgba(&mut value).changed();
        if changed {
            *color = hex(value.to_srgba_unmultiplied());
        }
        changed
    })
    .inner
}

fn number(ui: &mut egui::Ui, label: &str, v: &mut f32, speed: f32, range: std::ops::RangeInclusive<f32>) -> bool {
    ui.horizontal(|ui| {
        ui.label(label);
        ui.add(DragValue::new(v).speed(speed).range(range)).changed()
    })
    .inner
}

fn transition(ui: &mut egui::Ui, label: &str, value: &mut Option<Transition>) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        let name = value.map_or("None".to_string(), |t| format!("{:?}", t.kind));
        egui::ComboBox::from_id_salt(label).width(100.0).selected_text(name).show_ui(ui, |ui| {
            if ui.selectable_label(value.is_none(), "None").clicked() {
                *value = None;
                changed = true;
            }
            for kind in TransitionKind::ALL {
                if ui.selectable_label(value.is_some_and(|t| t.kind == kind), format!("{kind:?}")).clicked() {
                    *value = Some(Transition { kind, seconds: value.map_or(0.6, |t| t.seconds) });
                    changed = true;
                }
            }
        });
        ui.label(label);
        if let Some(t) = value {
            changed |= ui.add(DragValue::new(&mut t.seconds).speed(0.02).range(0.05..=30.0).suffix(" s")).changed();
        }
    });
    changed
}

fn layer_command(id: u64) -> Command {
    Command::UpdateLayer { id, name: None, content: None, start: None, end: None, visible: None, blend: None }
}

impl App {
    pub(super) fn shortcuts(&mut self, ctx: &egui::Context) {
        use egui::{Key, KeyboardShortcut, Modifiers};
        if ctx.egui_wants_keyboard_input() {
            return;
        }
        let pressed = |m, k| ctx.input_mut(|i| i.consume_shortcut(&KeyboardShortcut::new(m, k)));
        if pressed(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z) || pressed(Modifiers::COMMAND, Key::Y) {
            self.travel(true);
        } else if pressed(Modifiers::COMMAND, Key::Z) {
            self.travel(false);
        }
        if pressed(Modifiers::NONE, Key::Space) {
            self.playing = !self.playing;
        }
        if pressed(Modifiers::NONE, Key::S) {
            self.split();
        }
        if let Some(id) = self.selected {
            if pressed(Modifiers::NONE, Key::Delete) {
                self.change(Command::RemoveLayer { id });
            }
            if pressed(Modifiers::COMMAND, Key::D) {
                self.change(Command::DuplicateLayer { id });
            }
        }
    }

    pub(super) fn toolbar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            let dir = self.store.dir().to_path_buf();
            let dialog = || rfd::FileDialog::new().add_filter("Motion Studio project", &["json"]).set_directory(&dir);
            if ui.button("New").clicked() {
                if let Some(path) = dialog().set_file_name("project.json").save_file() {
                    // The dialog has already asked before replacing a file.
                    let _ = std::fs::remove_file(&path);
                    let _ = std::fs::remove_file(path.with_extension("history"));
                    self.open(path);
                }
            }
            if ui.button("Open").clicked() {
                if let Some(path) = dialog().pick_file() {
                    self.open(path);
                }
            }
            ui.separator();
            if ui.button("Undo").clicked() {
                self.travel(false);
            }
            if ui.button("Redo").clicked() {
                self.travel(true);
            }
            ui.separator();
            if ui.add_enabled(self.selected.is_some(), egui::Button::new("Split (S)")).clicked() {
                self.split();
            }
            if ui.button(if self.playing { "Pause" } else { "Play" }).clicked() {
                self.playing = !self.playing;
            }
            ui.monospace(format!("{:6.2} / {:.2} s", self.time, self.project.duration));
            ui.separator();
            let state = self.export.clone();
            match state {
                Some(state) => {
                    let mut s = state.lock().unwrap_or_else(|e| e.into_inner());
                    if let Some(done) = s.done.take() {
                        self.message = match done {
                            Ok(p) => format!("Saved {}", p.display()),
                            Err(e) => e,
                        };
                        self.export = None;
                    } else {
                        ui.add(egui::ProgressBar::new(s.progress).desired_width(160.0).show_percentage());
                        if ui.button("Cancel").clicked() {
                            s.cancel = true;
                        }
                    }
                }
                None => {
                    for (label, ext) in [("Export MP4", "mp4"), ("GIF", "gif"), ("PNG frame", "png")] {
                        if ui.button(label).clicked() {
                            let file = rfd::FileDialog::new()
                                .add_filter(ext, &[ext])
                                .set_file_name(format!("{}.{ext}", self.project.name))
                                .save_file();
                            if let Some(mut out) = file {
                                out.set_extension(ext);
                                self.export_to(out, ui.ctx().clone());
                            }
                        }
                    }
                }
            }
            ui.separator();
            ui.toggle_value(&mut self.show_connect, "Connect AI (MCP)");
            ui.colored_label(Color32::from_rgb(255, 170, 80), &self.message);
        });
    }

    fn add(&mut self, content: Content) {
        let layer = LayerSpec { content, name: None, start: None, end: None, x: None, y: None };
        self.change(Command::AddLayer { layer });
    }

    fn pick(&self, name: &str, extensions: &[&str]) -> Option<String> {
        let path = rfd::FileDialog::new().add_filter(name, extensions).pick_file()?;
        // Keep the path relative when the file is in the project folder, so the folder can move.
        let short = path.strip_prefix(self.store.dir()).unwrap_or(&path);
        Some(short.to_string_lossy().into_owned())
    }

    pub(super) fn layer_list(&mut self, ui: &mut egui::Ui) {
        egui::ScrollArea::vertical().show(ui, |ui| {
            ui.heading("Add");
            ui.horizontal_wrapped(|ui| {
                let white = || "#ffffff".to_string();
                if ui.button("Text").clicked() {
                    self.add(Content::Text {
                        text: "نص جديد".into(), size: 72.0, color: white(), font: String::new()
                    });
                }
                if ui.button("Rectangle").clicked() {
                    self.add(Content::Rect { width: 300.0, height: 180.0, color: "#ff4d6d".into(), radius: 16.0 });
                }
                if ui.button("Ellipse").clicked() {
                    self.add(Content::Ellipse { width: 220.0, height: 220.0, color: "#4dabff".into() });
                }
                if ui.button("Image").clicked() {
                    if let Some(path) = self.pick("Pictures", &["png", "jpg", "jpeg", "webp", "gif", "bmp"]) {
                        self.add(Content::Image { path });
                    }
                }
                if ui.button("Video").clicked() {
                    if let Some(path) = self.pick("Video", &["mp4", "mov", "mkv", "webm", "avi"]) {
                        self.add(Content::Video { path, offset: 0.0, volume: 1.0 });
                    }
                }
                if ui.button("Audio").clicked() {
                    if let Some(path) = self.pick("Audio", &["mp3", "wav", "m4a", "aac", "ogg", "flac"]) {
                        self.add(Content::Audio { path, offset: 0.0, volume: 1.0 });
                    }
                }
            });
            ui.menu_button("Templates (replace layers)", |ui| {
                for (name, purpose) in TEMPLATES {
                    if ui.button(name).on_hover_text(purpose).clicked() {
                        self.change(Command::Template { name: name.into(), title: "عنوان الفيديو".into() });
                        self.selected = None;
                        ui.close();
                    }
                }
            });
            ui.separator();
            ui.heading("Layers");
            let rows: Vec<_> = self.project.layers.iter().rev().map(|l| (l.id, l.name.clone(), l.visible)).collect();
            for (id, name, mut visible) in rows {
                ui.horizontal(|ui| {
                    if ui.checkbox(&mut visible, "").changed() {
                        let mut c = layer_command(id);
                        if let Command::UpdateLayer { visible: v, .. } = &mut c {
                            *v = Some(visible);
                        }
                        self.change(c);
                    }
                    if ui.selectable_label(self.selected == Some(id), name).clicked() {
                        self.selected = Some(id);
                    }
                });
            }
        });
    }

    pub(super) fn properties(&mut self, ui: &mut egui::Ui) {
        egui::ScrollArea::vertical().show(ui, |ui| {
            match self.selected.and_then(|id| self.project.layer(id).cloned()) {
                Some(layer) => self.layer_properties(ui, layer),
                None => self.canvas_properties(ui),
            }
        });
    }

    fn canvas_properties(&mut self, ui: &mut egui::Ui) {
        ui.heading("Project");
        let p = &self.project;
        let (mut w, mut h, mut fps, mut d, mut bg) = (p.width, p.height, p.fps, p.duration, p.background.clone());
        let mut changed = false;
        ui.horizontal(|ui| {
            for (label, sw, sh) in [("16:9", 1280, 720), ("9:16", 720, 1280), ("1:1", 1080, 1080)] {
                if ui.button(label).clicked() {
                    (w, h) = (sw, sh);
                    changed = true;
                }
            }
        });
        for (label, value, max) in [("Width", &mut w, MAX_SIDE), ("Height", &mut h, MAX_SIDE), ("FPS", &mut fps, 120)] {
            ui.horizontal(|ui| {
                ui.label(label);
                changed |= ui.add(DragValue::new(value).range(if label == "FPS" { 1 } else { 16 }..=max)).changed();
            });
        }
        changed |= number(ui, "Seconds", &mut d, 0.1, 0.1..=MAX_SECONDS);
        changed |= color_field(ui, "Background", &mut bg);
        if changed {
            self.change(Command::SetCanvas {
                name: None,
                width: Some(w),
                height: Some(h),
                fps: Some(fps),
                duration: Some(d),
                background: Some(bg),
            });
        }
    }

    /// A value at the playhead. Editing an animated one adds a key there.
    fn property(&mut self, ui: &mut egui::Ui, layer: &Layer, prop: Prop) {
        let track = layer.track(prop);
        let t = self.time;
        let mut v = track.at(t);
        let (speed, range) = match prop {
            Prop::Scale => (0.01, 0.0..=20.0),
            Prop::Opacity => (0.01, 0.0..=1.0),
            _ => (1.0, -20000.0..=20000.0),
        };
        let here = track.keys.iter().find(|k| (k.t - t).abs() < 0.02).copied();
        ui.horizontal(|ui| {
            ui.label(format!("{prop:?}"));
            if ui.add(DragValue::new(&mut v).speed(speed).range(range)).changed() {
                self.change(if track.keys.is_empty() {
                    Command::Set { id: layer.id, prop, value: v }
                } else {
                    let (t, ease) = here.map_or((t, Ease::default()), |k| (k.t, k.ease));
                    Command::Keyframe { id: layer.id, prop, t, value: v, ease }
                });
            }
            match here {
                Some(k) => {
                    if ui.button("- key").clicked() {
                        self.change(Command::RemoveKeyframe { id: layer.id, prop, t: k.t });
                    }
                    let mut ease = k.ease;
                    egui::ComboBox::from_id_salt(("ease", prop as u8))
                        .width(90.0)
                        .selected_text(format!("{ease:?}"))
                        .show_ui(ui, |ui| {
                            for e in
                                [Ease::Linear, Ease::EaseIn, Ease::EaseOut, Ease::EaseInOut, Ease::Back, Ease::Hold]
                            {
                                ui.selectable_value(&mut ease, e, format!("{e:?}"));
                            }
                        });
                    if ease != k.ease {
                        self.change(Command::Keyframe { id: layer.id, prop, t: k.t, value: k.v, ease });
                    }
                }
                None => {
                    if ui.button("+ key").clicked() {
                        self.change(Command::Keyframe { id: layer.id, prop, t, value: v, ease: Ease::default() });
                    }
                }
            }
        });
    }

    fn layer_properties(&mut self, ui: &mut egui::Ui, layer: Layer) {
        let id = layer.id;
        let mut name = layer.name.clone();
        let mut content = layer.content.clone();
        let mut blend = layer.blend;
        let mut update = layer_command(id);
        ui.heading("Layer");
        let renamed = ui.text_edit_singleline(&mut name).changed();
        let edited = match &mut content {
            Content::Rect { width, height, color, radius } => {
                number(ui, "Width", width, 1.0, 1.0..=8000.0)
                    | number(ui, "Height", height, 1.0, 1.0..=8000.0)
                    | number(ui, "Corner", radius, 0.5, 0.0..=4000.0)
                    | color_field(ui, "Colour", color)
            }
            Content::Ellipse { width, height, color } => {
                number(ui, "Width", width, 1.0, 1.0..=8000.0)
                    | number(ui, "Height", height, 1.0, 1.0..=8000.0)
                    | color_field(ui, "Colour", color)
            }
            Content::Text { text, size, color, font } => {
                let mut picked = false;
                let shown = if font.is_empty() { "Cairo" } else { font.as_str() }.to_string();
                egui::ComboBox::from_label("Font").selected_text(shown).show_ui(ui, |ui| {
                    for name in FONTS {
                        picked |= ui.selectable_value(font, name.to_string(), name).changed();
                    }
                });
                picked
                    | ui.text_edit_multiline(text).changed()
                    | number(ui, "Size", size, 1.0, 1.0..=1000.0)
                    | color_field(ui, "Colour", color)
            }
            Content::Image { path } => {
                ui.label(path.as_str());
                false
            }
            Content::Video { path, offset, volume } | Content::Audio { path, offset, volume } => {
                ui.label(path.as_str());
                number(ui, "Skip (s)", offset, 0.05, 0.0..=36000.0) | number(ui, "Volume", volume, 0.01, 0.0..=4.0)
            }
        };
        let (mut start, mut end) = (layer.start, layer.end);
        let timed = number(ui, "Start", &mut start, 0.05, 0.0..=MAX_SECONDS)
            | number(ui, "End", &mut end, 0.05, 0.05..=MAX_SECONDS);
        egui::ComboBox::from_label("Blend").selected_text(format!("{blend:?}")).show_ui(ui, |ui| {
            for b in [Blend::Normal, Blend::Multiply, Blend::Screen, Blend::Overlay, Blend::Add] {
                ui.selectable_value(&mut blend, b, format!("{b:?}"));
            }
        });
        if renamed || edited || timed || blend != layer.blend {
            if let Command::UpdateLayer { name: n, content: c, start: s, end: e, blend: b, .. } = &mut update {
                // All fields, so that successive drags merge into one complete command.
                (*n, *c, *s, *e, *b) =
                    (Some(name), Some(content), Some(start), Some(end.max(start + 0.05)), Some(blend));
            }
            self.change(update);
        }

        ui.separator();
        ui.heading("Clip");
        let (mut speed, mut crop, mut fade_in, mut fade_out) = (layer.speed, layer.crop, layer.fade_in, layer.fade_out);
        let mut clip = false;
        if matches!(layer.content, Content::Video { .. } | Content::Audio { .. }) {
            clip |= number(ui, "Speed", &mut speed, 0.01, 0.25..=4.0);
        }
        clip |= number(ui, "Fade in (s)", &mut fade_in, 0.05, 0.0..=MAX_SECONDS);
        clip |= number(ui, "Fade out (s)", &mut fade_out, 0.05, 0.0..=MAX_SECONDS);
        if !matches!(layer.content, Content::Audio { .. }) {
            ui.collapsing("Crop", |ui| {
                for (label, side) in [
                    ("Left", &mut crop.left),
                    ("Top", &mut crop.top),
                    ("Right", &mut crop.right),
                    ("Bottom", &mut crop.bottom),
                ] {
                    // Opposite sides together always leave some of the picture.
                    clip |= ui.add(Slider::new(side, 0.0..=0.47).text(label)).changed();
                }
            });
        }
        if clip {
            self.change(Command::SetClip {
                id,
                speed: Some(speed),
                crop: Some(crop),
                fade_in: Some(fade_in),
                fade_out: Some(fade_out),
            });
        }

        if !matches!(layer.content, Content::Audio { .. }) {
            self.look_properties(ui, &layer);
        }

        ui.separator();
        ui.heading("Transform");
        for prop in Prop::ALL {
            self.property(ui, &layer, prop);
        }

        ui.separator();
        ui.heading("Effects");
        let mut effects = layer.effects.clone();
        let mut changed = false;
        let mut remove = None;
        for (i, e) in effects.iter_mut().enumerate() {
            ui.push_id(i, |ui| {
                ui.horizontal(|ui| {
                    ui.strong(match e {
                        Effect::Brightness { .. } => "Brightness",
                        Effect::Contrast { .. } => "Contrast",
                        Effect::Saturation { .. } => "Saturation",
                        Effect::Invert => "Invert",
                        Effect::Blur { .. } => "Blur",
                        Effect::Tint { .. } => "Tint",
                        Effect::ChromaKey { .. } => "Green screen",
                        Effect::Sepia { .. } => "Sepia",
                        Effect::Hue { .. } => "Hue",
                        Effect::Temperature { .. } => "Temperature",
                        Effect::Vignette { .. } => "Vignette",
                        Effect::Pixelate { .. } => "Pixelate",
                    });
                    if ui.small_button("remove").clicked() {
                        remove = Some(i);
                    }
                });
                changed |= match e {
                    Effect::Brightness { amount } | Effect::Contrast { amount } | Effect::Saturation { amount } => {
                        ui.add(Slider::new(amount, -1.0..=1.0)).changed()
                    }
                    Effect::Blur { radius } => ui.add(Slider::new(radius, 0.0..=100.0)).changed(),
                    Effect::Tint { color, amount } => {
                        color_field(ui, "Colour", color) | ui.add(Slider::new(amount, 0.0..=1.0)).changed()
                    }
                    Effect::ChromaKey { color, tolerance } => {
                        color_field(ui, "Key colour", color) | ui.add(Slider::new(tolerance, 0.0..=1.0)).changed()
                    }
                    Effect::Temperature { amount } => ui.add(Slider::new(amount, -1.0..=1.0)).changed(),
                    Effect::Sepia { amount } | Effect::Vignette { amount } => {
                        ui.add(Slider::new(amount, 0.0..=1.0)).changed()
                    }
                    Effect::Hue { degrees } => ui.add(Slider::new(degrees, -180.0..=180.0)).changed(),
                    Effect::Pixelate { size } => ui.add(Slider::new(size, 1.0..=80.0)).changed(),
                    Effect::Invert => false,
                };
            });
        }
        if let Some(i) = remove {
            effects.remove(i);
            changed = true;
        }
        ui.menu_button("Add effect", |ui| {
            let choices = [
                ("Brightness", Effect::Brightness { amount: 0.2 }),
                ("Contrast", Effect::Contrast { amount: 0.2 }),
                ("Saturation", Effect::Saturation { amount: 0.4 }),
                ("Black and white", Effect::Saturation { amount: -1.0 }),
                ("Invert", Effect::Invert),
                ("Blur", Effect::Blur { radius: 8.0 }),
                ("Tint", Effect::Tint { color: "#ff4d6d".into(), amount: 0.5 }),
                ("Green screen", Effect::ChromaKey { color: "#00ff00".into(), tolerance: 0.35 }),
            ];
            let more = [
                ("Sepia", Effect::Sepia { amount: 1.0 }),
                ("Hue", Effect::Hue { degrees: 90.0 }),
                ("Warm", Effect::Temperature { amount: 0.5 }),
                ("Cool", Effect::Temperature { amount: -0.5 }),
                ("Vignette", Effect::Vignette { amount: 0.6 }),
                ("Pixelate", Effect::Pixelate { size: 16.0 }),
            ];
            let looks: [(&str, Vec<Effect>); 3] = [
                (
                    "Look: cinema",
                    vec![
                        Effect::Contrast { amount: 0.2 },
                        Effect::Temperature { amount: -0.2 },
                        Effect::Vignette { amount: 0.5 },
                    ],
                ),
                (
                    "Look: vintage",
                    vec![
                        Effect::Sepia { amount: 0.6 },
                        Effect::Contrast { amount: -0.1 },
                        Effect::Vignette { amount: 0.4 },
                    ],
                ),
                ("Look: vivid", vec![Effect::Saturation { amount: 0.5 }, Effect::Contrast { amount: 0.15 }]),
            ];
            for (label, set) in looks {
                if ui.button(label).clicked() {
                    effects = set;
                    changed = true;
                    ui.close();
                }
            }
            ui.separator();
            for (label, effect) in choices.into_iter().chain(more) {
                if ui.button(label).clicked() {
                    effects.push(effect);
                    changed = true;
                    ui.close();
                }
            }
        });
        if changed {
            self.change(Command::SetEffects { id, effects });
        }

        ui.separator();
        ui.horizontal(|ui| {
            if ui.button("Duplicate").clicked() {
                self.change(Command::DuplicateLayer { id });
            }
            if ui.button("Delete").clicked() {
                self.change(Command::RemoveLayer { id });
            }
        });
    }

    /// Transitions, outline, shadow and mask.
    fn look_properties(&mut self, ui: &mut egui::Ui, layer: &Layer) {
        let id = layer.id;
        ui.separator();
        ui.heading("Transitions");
        let (mut enter, mut exit) = (layer.transition_in, layer.transition_out);
        let moved = transition(ui, "In", &mut enter) | transition(ui, "Out", &mut exit);
        if moved {
            self.change(Command::SetTransitions { id, enter, exit });
        }

        ui.separator();
        ui.collapsing("Outline and shadow", |ui| {
            let mut s = layer.style.clone();
            let changed = number(ui, "Outline", &mut s.outline, 0.2, 0.0..=100.0)
                | color_field(ui, "Outline colour", &mut s.outline_color)
                | number(ui, "Shadow x", &mut s.shadow_x, 0.5, -500.0..=500.0)
                | number(ui, "Shadow y", &mut s.shadow_y, 0.5, -500.0..=500.0)
                | number(ui, "Shadow blur", &mut s.shadow_blur, 0.5, 0.0..=100.0)
                | color_field(ui, "Shadow colour", &mut s.shadow_color);
            if changed {
                self.change(Command::SetStyle { id, style: s });
            }
        });
        ui.collapsing("Mask", |ui| {
            let mut on = layer.mask.is_some();
            let mut m = layer.mask.unwrap_or_default();
            let mut changed = ui.checkbox(&mut on, "Use a mask").changed();
            if on {
                ui.horizontal(|ui| {
                    changed |= ui.selectable_value(&mut m.shape, MaskShape::Rect, "Rectangle").changed();
                    changed |= ui.selectable_value(&mut m.shape, MaskShape::Ellipse, "Ellipse").changed();
                });
                for (label, v) in [("x", &mut m.x), ("y", &mut m.y), ("width", &mut m.width), ("height", &mut m.height)]
                {
                    changed |= ui.add(Slider::new(v, 0.0..=1.5).text(label)).changed();
                }
                changed |= ui.add(Slider::new(&mut m.feather, 0.0..=200.0).text("feather")).changed();
                changed |= ui.checkbox(&mut m.invert, "Invert").changed();
            }
            if changed {
                self.change(Command::SetMask { id, mask: on.then_some(m) });
            }
        });
    }

    pub(super) fn canvas(&mut self, ui: &mut egui::Ui) {
        let area = ui.available_rect_before_wrap();
        let (pw, ph) = (self.project.width as f32, self.project.height as f32);
        let fit = ((area.width() - 24.0) / pw).min((area.height() - 24.0) / ph).clamp(0.02, 4.0);
        let rect = egui::Rect::from_center_size(area.center(), egui::vec2(pw, ph) * fit);
        let zoom = (fit * ui.ctx().pixels_per_point()).min(1.0);
        // Rounded so that resizing the window does not redraw for every pixel.
        let zoom = (zoom * 20.0).ceil() / 20.0;
        let job = Job { project: self.project.clone(), base: self.store.dir().to_path_buf(), time: self.time, zoom };
        if let Some(texture) = self.worker.update(ui.ctx(), job, &mut self.message) {
            let uv = egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0));
            ui.painter().image(texture.id(), rect, uv, Color32::WHITE);
        }

        let response = ui.interact(area, ui.scope_id().with("canvas"), egui::Sense::click_and_drag());
        // Where the button went down: a drag is only reported after the pointer has moved.
        let pressed = ui.input(|i| i.pointer.press_origin()).or(response.interact_pointer_pos());
        let pointer = pressed.map(|p| (p - rect.min) / fit);
        if response.drag_started() || response.clicked() {
            self.playing = false;
            let t = self.time;
            self.selected = pointer.and_then(|p| {
                self.project.layers.iter().rev().filter(|l| l.active(t)).find_map(|l| {
                    let (_, (w, h)) = self.worker.sizes.iter().find(|s| s.0 == l.id)?;
                    // The pointer in the layer's own unrotated coordinates.
                    let d = p - egui::vec2(l.x.at(t), l.y.at(t));
                    let d = egui::emath::Rot2::from_angle(-l.rotation.at(t).to_radians()) * d;
                    let s = l.scale.at(t).abs();
                    (d.x.abs() <= w * s / 2.0 && d.y.abs() <= h * s / 2.0).then_some(l.id)
                })
            });
        }
        if response.dragged() {
            if let Some(layer) = self.selected.and_then(|id| self.project.layer(id).cloned()) {
                let delta = response.drag_delta() / fit;
                for (prop, d) in [(Prop::X, delta.x), (Prop::Y, delta.y)] {
                    if d == 0.0 {
                        continue;
                    }
                    let track = layer.track(prop);
                    let value = track.at(self.time) + d;
                    self.change(if track.keys.is_empty() {
                        Command::Set { id: layer.id, prop, value }
                    } else {
                        Command::Keyframe { id: layer.id, prop, t: self.time, value, ease: Ease::default() }
                    });
                }
            }
        }

        // Outline of the selected layer.
        if let Some(l) = self.selected.and_then(|id| self.project.layer(id)) {
            if let Some((_, (w, h))) = self.worker.sizes.iter().find(|s| s.0 == l.id) {
                let t = self.time;
                let half = egui::vec2(*w, *h) * l.scale.at(t) / 2.0;
                let turn = egui::emath::Rot2::from_angle(l.rotation.at(t).to_radians());
                let centre = egui::vec2(l.x.at(t), l.y.at(t));
                let corners = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]
                    .map(|(x, y)| rect.min + (centre + turn * egui::vec2(half.x * x, half.y * y)) * fit);
                let stroke = egui::Stroke::new(1.5, Color32::from_rgb(90, 170, 255));
                ui.painter().add(egui::Shape::closed_line(corners.to_vec(), stroke));
            }
        }
    }

    pub(super) fn connect_window(&mut self, ctx: &egui::Context) {
        let exe = std::env::current_exe().map(|p| p.display().to_string()).unwrap_or_else(|_| "motion-studio".into());
        let config = serde_json::to_string_pretty(&serde_json::json!({
            "mcpServers": { "motion-studio": { "command": exe, "args": ["mcp"] } }
        }))
        .unwrap_or_default();
        let code = format!("claude mcp add motion-studio -- \"{exe}\" mcp");
        egui::Window::new("Connect AI (MCP)").open(&mut self.show_connect).default_width(460.0).show(ctx, |ui| {
            ui.label("An AI app on this computer can build and edit the open project while you watch.");
            for (title, value) in [
                ("Claude Desktop: add to claude_desktop_config.json", &config),
                ("Claude Code: run this command", &code),
            ] {
                ui.separator();
                ui.strong(title);
                ui.code(value);
                if ui.button("Copy").clicked() {
                    ui.ctx().copy_text(value.clone());
                }
            }
        });
    }
}
