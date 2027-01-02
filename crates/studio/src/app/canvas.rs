//! The picture: select, move, resize, turn and draw on it, with play controls below.
use super::lang::t;
use super::theme::*;
use super::widgets::*;
use super::{icons, lang, worker::Job, App, Section};
use eframe::egui::{self, pos2, vec2, Color32, CursorIcon, Id, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2};
use studio_core::*;

#[derive(Default)]
pub struct State {
    /// Canvas size on screen; 0 fits the space there is.
    zoom: f32,
    shift: Vec2,
    quality: Quality,
    /// The layer, its place and its values when a handle was grabbed.
    grabbed: Option<Grab>,
    /// Lines that the moving layer is lined up with.
    guides: (bool, bool),
}

#[derive(Clone, Copy, PartialEq, Default)]
enum Quality {
    #[default]
    Auto,
    Full,
    Half,
    Quarter,
}

#[derive(Clone, Copy, PartialEq)]
enum Handle {
    Body,
    Corner,
    Turn,
}

#[derive(Clone)]
struct Grab {
    handle: Handle,
    from: Pos2,
    /// Where the middles of the selected layers were on the canvas.
    layers: Vec<(u64, f32, f32)>,
    scale: f32,
    rotation: f32,
}

/// Whether dark letters are easier to read on this colour.
pub fn is_light(color: &str) -> bool {
    let [r, g, b, a] = parse_color(color).unwrap_or([0; 4]).map(|v| v as f32 / 255.0);
    (0.3 * r + 0.59 * g + 0.11 * b) * a > 0.6
}

fn clock(t: f32, fps: u32) -> String {
    let frame = ((t * fps as f32).round() as u32) % fps.max(1);
    let whole = ((t * fps as f32).round() as u32) / fps.max(1);
    format!("{:02}:{:02}.{frame:02}", whole / 60, whole % 60)
}

impl App {
    pub(super) fn canvas(&mut self, ui: &mut Ui) {
        let full = ui.max_rect();
        let (area, bar) = full.split_top_bottom_at_y(full.max.y - 46.0);
        self.picture(ui, area);
        ui.painter().rect_filled(bar, 0, PANEL);
        self.transport(ui, bar.shrink2(vec2(10.0, 6.0)));
    }

    fn transport(&mut self, ui: &mut Ui, bar: Rect) {
        // Play controls read from left to right in every language, as the timeline does.
        let layout = egui::Layout::left_to_right(egui::Align::Center);
        let place = |r: Rect| egui::UiBuilder::new().max_rect(r).layout(layout);
        let fps = self.project.fps;
        ui.scope_builder(place(Rect::from_min_size(bar.min, vec2(190.0, bar.height()))), |ui| {
            let time = egui::RichText::new(clock(self.time, fps)).size(14.0).color(ACCENT);
            ui.label(time);
            let total = format!("/ {}", clock(self.project.duration, fps));
            ui.label(egui::RichText::new(total).size(13.0).color(WEAK));
        });
        let middle = Rect::from_center_size(bar.center(), vec2(188.0, bar.height()));
        ui.scope_builder(place(middle), |ui| {
            let about = Tip(t("البداية", "Start"), t("يعود إلى أول الفيديو", "Back to the beginning"), "Home");
            if icon_button(ui, icons::START, false, about).clicked() {
                self.seek(0.0);
            }
            let about = Tip(t("الإطار السابق", "Previous frame"), t("مع Shift يرجع ثانية", "With Shift, a second"), "←");
            if icon_button(ui, icons::PREV, false, about).clicked() {
                self.step(-1.0);
            }
            let (rect, play) = ui.allocate_exact_size(vec2(36.0, 34.0), Sense::click());
            let fill = if play.hovered() { Color32::from_rgb(255, 132, 106) } else { ACCENT };
            ui.painter().circle_filled(rect.center(), 17.0, fill);
            let icon = if self.playing { icons::PAUSE } else { icons::PLAY };
            paint_icon(ui.painter(), rect.center(), icon, 18.0, Color32::from_rgb(30, 12, 8));
            let about =
                Tip(t("تشغيل وإيقاف", "Play and pause"), t("يعرض الفيديو مع الصوت", "Plays with sound"), "Space");
            if tip(play, about).clicked() {
                self.playing = !self.playing;
            }
            let about = Tip(t("الإطار التالي", "Next frame"), t("مع Shift يتقدم ثانية", "With Shift, a second"), "→");
            if icon_button(ui, icons::NEXT, false, about).clicked() {
                self.step(1.0);
            }
            let about = Tip(t("النهاية", "End"), t("ينتقل إلى آخر الفيديو", "To the end of the video"), "End");
            if icon_button(ui, icons::END, false, about).clicked() {
                self.seek(self.project.duration);
            }
        });
        let layout = egui::Layout::right_to_left(egui::Align::Center);
        let end = Rect::from_min_max(pos2(middle.max.x + 8.0, bar.min.y), bar.max);
        ui.scope_builder(egui::UiBuilder::new().max_rect(end).layout(layout), |ui| {
            let about = Tip(t("ملاءمة", "Fit"), t("يعرض الصورة كاملة في المساحة", "Shows the whole picture"), "");
            if icon_button(ui, icons::FIT, self.canvas.zoom == 0.0, about).clicked() {
                (self.canvas.zoom, self.canvas.shift) = (0.0, Vec2::ZERO);
            }
            let about = Tip(t("تكبير", "Zoom in"), t("أو Ctrl مع عجلة الماوس", "Or Ctrl and the mouse wheel"), "");
            let about_out = Tip(t("تصغير", "Zoom out"), t("أو Ctrl مع عجلة الماوس", "Or Ctrl and the mouse wheel"), "");
            let (bigger, smaller) =
                (icon_button(ui, icons::ZOOM_IN, false, about), icon_button(ui, icons::ZOOM_OUT, false, about_out));
            let step = if bigger.clicked() {
                1.25
            } else if smaller.clicked() {
                0.8
            } else {
                1.0
            };
            if step != 1.0 {
                let now = ui.data(|d| d.get_temp::<f32>(Id::unique("canvas fit"))).unwrap_or(0.5);
                self.canvas.zoom = (now * step).clamp(0.05, 6.0);
            }
            let about = Tip(
                t("جودة العرض", "Preview quality"),
                t(
                    "للعرض هنا فقط، ولا تؤثر على التصدير. التلقائي يخففها إذا تقطّع العرض",
                    "Only here, not in the export. Auto lowers it if playback stutters",
                ),
                "",
            );
            let pages = Tip(
                t("الصفحات", "Pages"),
                t(
                    "لتصميم من عدة صفحات مثل عرض أو كتيّب. PageUp وPageDown للتنقل بينها",
                    "For a design of several pages, such as slides or a booklet. PageUp and PageDown go through them",
                ),
                "",
            );
            let many = !self.project.pages.is_empty();
            if icon_button(ui, icons::PAGES, self.project.design || many, pages).clicked() && !many {
                self.change(Command::SetDesign { on: !self.project.design });
            }
            let gauge = icon_button(ui, icons::GAUGE, self.canvas.quality != Quality::Auto, about);
            egui::Popup::menu(&gauge).show(|ui| {
                for (q, name) in [
                    (Quality::Auto, t("تلقائية", "Automatic")),
                    (Quality::Full, t("كاملة", "Full")),
                    (Quality::Half, t("نصف", "Half")),
                    (Quality::Quarter, t("ربع (أسرع)", "Quarter (fastest)")),
                ] {
                    let mark = if self.canvas.quality == q { icons::CHECK } else { ' ' };
                    if menu_item(ui, mark, name, "", true) {
                        self.canvas.quality = q;
                    }
                }
            });
        });
    }

    fn picture(&mut self, ui: &mut Ui, area: Rect) {
        let painter = ui.painter_at(area);
        let size = vec2(self.project.width as f32, self.project.height as f32);
        let space = area.size() - vec2(36.0, 30.0);
        let fitting = (space.x / size.x).min(space.y / size.y).clamp(0.02, 6.0);
        let fit = if self.canvas.zoom > 0.0 { self.canvas.zoom } else { fitting };
        ui.data_mut(|d| d.insert_temp(Id::unique("canvas fit"), fit));
        let rect = Rect::from_center_size(area.center() + self.canvas.shift, size * fit);

        let sharp = (fit * ui.ctx().pixels_per_point()).min(1.0);
        let k = match self.canvas.quality {
            Quality::Full => 1.0,
            Quality::Half => 0.5,
            Quality::Quarter => 0.25,
            // Each step draws a quarter of the pixels.
            Quality::Auto if self.playing => {
                let budget = 1.0 / self.project.fps as f32;
                let steps = ui.data(|d| d.get_temp::<i32>(Id::unique("auto quality"))).unwrap_or(0);
                let next = if self.worker.seconds > budget * 1.1 {
                    (steps + 1).min(2)
                } else if self.worker.seconds < budget * 0.2 {
                    (steps - 1).max(0)
                } else {
                    steps
                };
                // Not more than once a second, as the measure needs time to follow.
                let now = ui.input(|i| i.time);
                let last = ui.data(|d| d.get_temp::<f64>(Id::unique("auto quality at"))).unwrap_or(0.0);
                if next != steps && now - last > 1.0 {
                    ui.data_mut(|d| {
                        d.insert_temp(Id::unique("auto quality"), next);
                        d.insert_temp(Id::unique("auto quality at"), now);
                    });
                }
                0.5f32.powi(steps)
            }
            Quality::Auto => 1.0,
        };
        // Rounded so that resizing the window does not redraw for every pixel.
        let zoom = (sharp * k * 20.0).ceil() / 20.0;
        let base = self.store.dir().to_path_buf();
        let job = Job { project: self.project.clone(), base, time: self.time, zoom, ghost: self.ghost() };
        painter.rect_filled(rect.expand(1.0), 0, LINE);
        painter.rect_filled(rect, 0, Color32::BLACK);
        if let Some(texture) = self.worker.update(ui.ctx(), job) {
            let uv = Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0));
            painter.image(texture.id(), rect, uv, Color32::WHITE);
        }
        if let Some(e) = &self.worker.error {
            let text = lang::explain(e);
            let strip =
                Rect::from_center_size(pos2(area.center().x, area.max.y - 22.0), vec2(area.width() - 40.0, 30.0));
            painter.rect_filled(strip, RADIUS, Color32::from_rgb(74, 26, 32));
            write(&painter, strip.shrink(6.0), &text, 13.0, TEXT, Side::Center);
        }

        let response = ui.interact(area, Id::unique("canvas"), Sense::click_and_drag());
        self.canvas_wheel(ui, &response, fit, area);
        if let Some(path) = response.dnd_release_payload::<String>() {
            self.place(&path, Some(self.time));
        }
        if self.project.layers.is_empty() && !self.brush.on {
            self.empty_hint(ui, &painter, rect);
        }
        if self.brush.on {
            return self.draw(ui, &painter, &response, rect, fit);
        }
        if response.dragged_by(egui::PointerButton::Middle) {
            self.canvas.zoom = fit;
            self.canvas.shift += response.drag_delta();
            return;
        }
        if self.use_hand(ui, &painter, &response, (rect, fit)) {
            return;
        }
        self.edit_on_canvas(ui, &painter, &response, rect, fit);
        response.context_menu(|ui| self.clip_menu(ui));
    }

    fn canvas_wheel(&mut self, ui: &Ui, response: &egui::Response, fit: f32, area: Rect) {
        if !response.hovered() {
            return;
        }
        let k = ui.input(|i| i.zoom_delta());
        let Some(p) = ui.input(|i| i.pointer.hover_pos()).filter(|_| k != 1.0) else { return };
        let zoom = (fit * k).clamp(0.05, 6.0);
        // The point under the pointer stays where it is.
        let from = p - area.center() - self.canvas.shift;
        self.canvas.shift += from * (1.0 - zoom / fit);
        self.canvas.zoom = zoom;
    }

    fn empty_hint(&mut self, ui: &mut Ui, painter: &egui::Painter, rect: Rect) {
        let c = rect.center();
        let line = |y: f32| Rect::from_center_size(c + vec2(0.0, y), vec2(rect.width() - 20.0, 24.0));
        paint_icon(painter, c - vec2(0.0, 48.0), icons::AI, 40.0, ACCENT);
        // It is written on the page, which can be white.
        let (strong, weak) = if is_light(&self.project.background) { (BACK, FAINT) } else { (TEXT, WEAK) };
        write(painter, line(-8.0), t("ابدأ من هنا", "Start here"), 18.0, strong, Side::Center);
        let text = t("اسحب فيديو أو صورة إلى النافذة", "Drop a video or picture on the window");
        write(painter, line(20.0), text, 13.0, weak, Side::Center);
        let place = Rect::from_center_size(c + vec2(0.0, 58.0), vec2(200.0, 32.0));
        ui.scope_builder(egui::UiBuilder::new().max_rect(place), |ui| {
            let about = Tip(
                t("Claude", "Claude"),
                t("صف الفيديو الذي تريده وسيبنيه", "Describe a video and Claude builds it"),
                "",
            );
            let text = t("اطلب من Claude", "Ask Claude");
            if button(ui, Some(icons::CHAT), text, false, 200.0, about).clicked() {
                self.section = Section::Assistant;
            }
        });
    }

    fn draw(&mut self, ui: &mut Ui, painter: &egui::Painter, response: &egui::Response, rect: Rect, fit: f32) {
        let pointer = ui.input(|i| i.pointer.interact_pos());
        if let Some(p) = pointer.filter(|_| response.dragged() || response.is_pointer_button_down_on()) {
            let at = (p - rect.min) / fit;
            let far = self.brush.points.last().is_none_or(|l| (l[0] - at.x).hypot(l[1] - at.y) > 1.5);
            if far {
                self.brush.points.push([at.x, at.y]);
            }
        } else if !self.brush.points.is_empty() {
            let mut points = std::mem::take(&mut self.brush.points);
            // With a camera, the line is put on the scene where it is seen.
            if let Some(ground) = Plane::ground(&self.project, &Layer::default(), self.time) {
                points.iter_mut().for_each(|p| *p = ground.to_layer(*p).unwrap_or(*p));
            }
            let stroke = studio_core::Stroke { color: self.brush.color.clone(), width: self.brush.width, points };
            let (w, h) = (self.project.width as f32, self.project.height as f32);
            // Lines go on the selected drawing if it still covers the canvas where it lies.
            let open = self.current().filter(|l| {
                let flat = !l.pinned && Prop::DEPTH.iter().all(|p| l.track(*p).at(self.time) == 0.0);
                let still = flat
                    && l.x.at(self.time) == w / 2.0
                    && l.y.at(self.time) == h / 2.0
                    && l.scale.at(self.time) == 1.0;
                still && !l.locked && l.active(self.time)
            });
            match open.map(|l| (l.id, l.content.clone())) {
                Some((id, Content::Drawing { width, height, mut strokes })) if (width, height) == (w, h) => {
                    strokes.push(stroke);
                    let mut c = super::update(id);
                    if let Command::UpdateLayer { content, .. } = &mut c {
                        *content = Some(Content::Drawing { width, height, strokes });
                    }
                    self.change(c);
                    self.flush();
                }
                _ => {
                    let (start, end) = self.slot();
                    let content = Content::Drawing { width: w, height: h, strokes: vec![stroke] };
                    let layer = LayerSpec { content, start: Some(start), end: Some(end), ..LayerSpec::default() };
                    self.change(Command::AddLayer { layer });
                }
            }
        }
        let [r, g, b, a] = parse_color(&self.brush.color).unwrap_or([255; 4]);
        let ink = Color32::from_rgba_unmultiplied(r, g, b, a);
        let line: Vec<Pos2> = self.brush.points.iter().map(|[x, y]| rect.min + vec2(*x, *y) * fit).collect();
        painter.add(egui::Shape::line(line, Stroke::new(self.brush.width * fit, ink)));
        if let Some(p) = response.hover_pos() {
            painter.circle_stroke(p, self.brush.width * fit / 2.0, Stroke::new(1.0, TEXT));
            ui.ctx().set_cursor_icon(CursorIcon::Crosshair);
        }
    }

    /// Corners of a layer on screen.
    fn corners(&self, l: &Layer, rect: Rect, fit: f32) -> Option<[Pos2; 4]> {
        let (w, h) = self.worker.size_of(l.id)?;
        let plane = Plane::of(&self.project, l, self.time)?;
        let mut corners = [Pos2::ZERO; 4];
        for (to, (x, y)) in corners.iter_mut().zip([(-0.5, -0.5), (0.5, -0.5), (0.5, 0.5), (-0.5, 0.5)]) {
            *to = rect.min + Vec2::from(plane.to_canvas([x * w, y * h])?) * fit;
        }
        Some(corners)
    }

    /// Where the middle of a layer is on the canvas.
    fn middle(&self, l: &Layer) -> Option<Vec2> {
        Plane::of(&self.project, l, self.time)?.to_canvas([0.0, 0.0]).map(Vec2::from)
    }

    fn hit(&self, p: Vec2) -> Option<u64> {
        let t = self.time;
        let open = |airy: bool| {
            let fits = move |l: &&Layer| matches!(l.content, Content::Particles(_)) == airy;
            self.project.layers.iter().rev().filter(move |l| l.active(t) && !l.locked).filter(fits)
        };
        // Snow over the whole picture must not hide what lies under it from the pointer.
        open(false).chain(open(true)).find_map(|l| {
            let (w, h) = self.worker.size_of(l.id)?;
            // The pointer in the layer's own coordinates.
            let [x, y] = Plane::of(&self.project, l, t)?.to_layer(p.into())?;
            (x.abs() <= w / 2.0 && y.abs() <= h / 2.0).then_some(l.id)
        })
    }

    fn edit_on_canvas(&mut self, ui: &Ui, painter: &egui::Painter, response: &egui::Response, rect: Rect, fit: f32) {
        let t = self.time;
        let current = self.current().filter(|l| l.active(t) && !l.locked).cloned();
        let corners = current.as_ref().and_then(|l| self.corners(l, rect, fit));
        let knob = corners.and_then(|c| turn_knob(c, painter.clip_rect())).map(|(_, k)| k);
        let grab_at = |p: Pos2| {
            let near = |q: Pos2| q.distance(p) < 10.0;
            if knob.is_some_and(near) {
                Some(Handle::Turn)
            } else if corners.is_some_and(|c| c.iter().any(|q| near(*q))) {
                Some(Handle::Corner)
            } else {
                None
            }
        };
        if let Some(p) = response.hover_pos() {
            match grab_at(p) {
                Some(Handle::Turn) => ui.ctx().set_cursor_icon(CursorIcon::Grab),
                Some(_) => ui.ctx().set_cursor_icon(CursorIcon::ResizeNwSe),
                None if self.hit((p - rect.min) / fit).is_some() => ui.ctx().set_cursor_icon(CursorIcon::Move),
                None => {}
            }
        }
        // Where the button went down: a drag is only reported after the pointer has moved.
        let pressed = ui.input(|i| i.pointer.press_origin()).or(response.interact_pointer_pos());
        let add = ui.input(|i| i.modifiers.command || i.modifiers.shift);
        let started = response.drag_started_by(egui::PointerButton::Primary);
        if let Some(p) = pressed.filter(|_| started || response.clicked() || response.secondary_clicked()) {
            self.playing = false;
            let handle = grab_at(p).filter(|_| started);
            if handle.is_none() {
                match self.hit((p - rect.min) / fit) {
                    Some(id) if started && self.selected.contains(&id) => {}
                    Some(id) => {
                        // What follows something is moved by itself, not with the video.
                        let tied = |l: &Layer| (l.id == id && l.follows != 0) || l.follows == id;
                        let alone = self.project.layers.iter().any(tied);
                        self.select(id, add, alone || ui.input(|i| i.modifiers.alt));
                    }
                    None if !add => self.selected.clear(),
                    None => {}
                }
            }
            if started && !self.selected.is_empty() {
                let place = |id: &u64| {
                    let l = self.project.layer(*id).filter(|l| !l.locked)?;
                    self.middle(l).map(|m| (*id, m.x, m.y))
                };
                // What goes along with another selected layer is taken along by that one.
                let along = |id: &&u64| {
                    let l = self.project.layer(**id);
                    l.is_some_and(|l| self.project.parents(l).iter().any(|q| self.selected.contains(&q.id)))
                };
                let layers = self.selected.iter().filter(|id| !along(id)).filter_map(place).collect();
                let now = self.current();
                let (scale, rotation) = now.map_or((1.0, 0.0), |l| (l.scale.at(t), l.rotation.at(t)));
                let handle = handle.unwrap_or(Handle::Body);
                self.canvas.grabbed = Some(Grab { handle, from: p, layers, scale, rotation });
            }
        }
        if response.double_clicked() && current.as_ref().is_some_and(|l| matches!(l.content, Content::Text { .. })) {
            self.inspector.tab = super::inspector::Tab::Basic;
            self.inspector.write = true;
        } else if let Some(l) = current.as_ref().filter(|_| response.double_clicked()) {
            self.open_sheet(l.id);
        }
        if !response.dragged() {
            self.canvas.grabbed = None;
            self.canvas.guides = (false, false);
        }
        if let (Some(grab), Some(p)) = (self.canvas.grabbed.clone(), ui.input(|i| i.pointer.interact_pos())) {
            self.drag(ui, &grab, p, rect, fit);
        }

        let bright = Stroke::new(1.0, KEY);
        if self.canvas.guides.0 {
            painter.vline(rect.center().x, rect.y_range(), bright);
        }
        if self.canvas.guides.1 {
            painter.hline(rect.x_range(), rect.center().y, bright);
        }
        // Layers that draw nothing show as a cross, to be taken hold of.
        for l in self.project.layers.iter().filter(|l| l.active(t) && l.content == (Content::Control {})) {
            let Some(at) = self.middle(l).filter(|_| !self.playing).map(|m| rect.min + m * fit) else { continue };
            for line in [[at - vec2(9.0, 0.0), at + vec2(9.0, 0.0)], [at - vec2(0.0, 9.0), at + vec2(0.0, 9.0)]] {
                painter.line_segment(line, Stroke::new(3.0, BACK));
                painter.line_segment(line, Stroke::new(1.5, KEY));
            }
            painter.circle_stroke(at, 5.0, Stroke::new(1.5, KEY));
        }
        for id in &self.selected {
            let Some(l) = self.project.layer(*id).filter(|l| l.active(t)) else { continue };
            let Some(c) = self.corners(l, rect, fit) else { continue };
            painter.add(egui::Shape::closed_line(c.to_vec(), Stroke::new(1.5, ACCENT)));
            if l.locked || self.selected.last() != Some(id) {
                continue;
            }
            for q in c {
                let dot = Rect::from_center_size(q, vec2(9.0, 9.0));
                painter.rect(dot, 2, TEXT, Stroke::new(1.5, ACCENT), StrokeKind::Inside);
            }
            if let Some((top, knob)) = turn_knob(c, painter.clip_rect()) {
                painter.line_segment([top, knob], Stroke::new(1.5, ACCENT));
                painter.circle(knob, 8.0, TEXT, Stroke::new(1.5, ACCENT));
                paint_icon(painter, knob, icons::ROTATE, 10.0, BACK);
            }
        }
    }

    fn drag(&mut self, ui: &Ui, grab: &Grab, p: Pos2, rect: Rect, fit: f32) {
        let Some(l) = self.current().cloned().filter(|l| !l.locked) else { return };
        let Some(middle) = self.middle(&l).map(|m| rect.min + m * fit) else { return };
        let (shift, alt) = ui.input(|i| (i.modifiers.shift, i.modifiers.alt));
        match grab.handle {
            Handle::Corner => {
                let k = (p - middle).length() / (grab.from - middle).length().max(1.0);
                self.put(&l, Prop::Scale, (grab.scale * k).clamp(0.01, 50.0));
            }
            Handle::Turn => {
                let angle = |q: Pos2| (q - middle).angle().to_degrees();
                let mut turn = grab.rotation + angle(p) - angle(grab.from);
                turn = (turn + 180.0).rem_euclid(360.0) - 180.0;
                // Straight angles pull a little; Shift moves in steps of 15.
                let step = if shift { 15.0 } else { 90.0 };
                let near = (turn / step).round() * step;
                if shift || (!alt && (near - turn).abs() < 3.0) {
                    turn = near;
                }
                self.put(&l, Prop::Rotation, turn);
            }
            Handle::Body => {
                let mut d = (p - grab.from) / fit;
                if shift {
                    // Straight along one side.
                    if d.x.abs() > d.y.abs() {
                        d.y = 0.0;
                    } else {
                        d.x = 0.0;
                    }
                }
                let centre = vec2(self.project.width as f32, self.project.height as f32) / 2.0;
                self.canvas.guides = (false, false);
                if let Some((_, x, y)) = grab.layers.iter().find(|g| g.0 == l.id).filter(|_| !alt) {
                    if (x + d.x - centre.x).abs() * fit < 6.0 {
                        d.x = centre.x - x;
                        self.canvas.guides.0 = true;
                    }
                    if (y + d.y - centre.y).abs() * fit < 6.0 {
                        d.y = centre.y - y;
                        self.canvas.guides.1 = true;
                    }
                }
                for (id, x, y) in &grab.layers {
                    let Some(l) = self.project.layer(*id).cloned() else { continue };
                    let ground = Plane::ground(&self.project, &l, self.time);
                    let Some([x, y]) = ground.and_then(|g| g.to_layer([x + d.x, y + d.y])) else { continue };
                    self.put(&l, Prop::X, x);
                    self.put(&l, Prop::Y, y);
                }
            }
        }
    }

    /// Sets a value now: as a keyframe if the property is animated.
    fn put(&mut self, l: &Layer, prop: Prop, value: f32) {
        let track = l.track(prop);
        if (track.at(self.time) - value).abs() < 1e-4 {
            return;
        }
        if let Some(whole) = super::shift_path(l, prop, self.time, value) {
            self.change(whole);
            return;
        }
        // Changing these must not change the selection, which `change` does only for new layers.
        self.change(if track.keys.is_empty() {
            Command::Set { id: l.id, prop, value }
        } else {
            let near = track.keys.iter().find(|k| (k.t - self.time).abs() < 0.5 / self.project.fps as f32);
            let (t, ease) = near.map_or((self.time, Ease::default()), |k| (k.t, k.ease));
            Command::Keyframe { id: l.id, prop, t, value, ease }
        });
    }
}

/// The handle that turns a layer, and the edge it is tied to. Inside the layer when there is no room above it.
fn turn_knob(c: [Pos2; 4], view: Rect) -> Option<(Pos2, Pos2)> {
    let top = c[0].lerp(c[1], 0.5);
    let up = (top - c[0].lerp(c[2], 0.5)).normalized() * 24.0;
    let knob = if view.shrink(9.0).contains(top + up) { top + up } else { top - up };
    (up.is_finite() && up != Vec2::ZERO).then_some((top, knob))
}
