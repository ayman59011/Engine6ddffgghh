//! Tools that work on the picture of the selected clip itself: the points of its free mask,
//! cutting out by hand, the eraser, and marking what to follow.
use super::lang::{layer_name, rtl, t};
use super::theme::*;
use super::widgets::*;
use super::{icons, App};
use eframe::egui::{self, pos2, vec2, Color32, CursorIcon, Key, Modifiers, Pos2, Rect, Shape, Stroke, StrokeKind, Ui};
use studio_core::*;
use studio_render::remove::Mark;

#[derive(Clone, Copy, PartialEq, Default, Debug)]
pub enum Tool {
    #[default]
    None,
    /// Each click puts a point of a new shape.
    Points,
    /// The points of the shape can be dragged.
    Edit,
    /// A line drawn around a part cuts it out.
    Lasso,
    Erase,
    /// Brings back what was erased.
    Restore,
    /// A box around something in a video, to follow it.
    Target,
    /// A brush over something to remove, or a line around it.
    Sweep,
    Around,
    /// A line for a text to run along, and then its points.
    Route,
    /// A shape for the layer to turn into, by its place among its changes.
    Form(usize),
}

pub struct State {
    pub tool: Tool,
    /// The layer that the tool was taken for.
    layer: u64,
    /// The shape being drawn, in fractions of the layer's whole picture.
    points: Vec<[f32; 2]>,
    /// The point that was touched last.
    picked: Option<usize>,
    held: Option<Held>,
    /// Width of the eraser in pixels of the project, and how soft it is.
    width: f32,
    soft: f32,
    /// The box around what to follow, as left, top, width and height, and when it was drawn.
    mark: Option<(f32, [f32; 4])>,
    /// What goes along: a layer, or the free mask of the clip. The likeliest until one is chosen.
    follower: Option<Option<u64>>,
    with_size: bool,
    /// What is to be removed, and when it was marked.
    gone: Mark,
    gone_at: f32,
}

impl Default for State {
    fn default() -> Self {
        Self {
            tool: Tool::None,
            layer: 0,
            points: Vec::new(),
            picked: None,
            held: None,
            width: 60.0,
            soft: 0.3,
            mark: None,
            follower: None,
            with_size: true,
            gone: Mark::default(),
            gone_at: 0.0,
        }
    }
}

/// What is being dragged: one point or the whole shape, and how it was.
struct Held {
    point: Option<usize>,
    from: [f32; 2],
    points: Vec<[f32; 2]>,
}

/// Where the picture of a layer lies on screen.
#[derive(Clone, Copy)]
pub struct Lay {
    plane: Plane,
    /// The canvas on screen: its corner and how large it is.
    corner: Pos2,
    fit: f32,
    /// Natural size of the part that is left by the crop.
    size: egui::Vec2,
    crop: Crop,
}

impl Lay {
    /// From the middle of what the crop leaves, in pixels.
    fn own(self, [x, y]: [f32; 2]) -> [f32; 2] {
        let c = self.crop;
        let inside = vec2((x - c.left) / (1.0 - c.left - c.right), (y - c.top) / (1.0 - c.top - c.bottom));
        ((inside - vec2(0.5, 0.5)) * self.size).into()
    }

    pub fn to_screen(self, at: [f32; 2]) -> Pos2 {
        // What is behind the camera is put far outside the window.
        let on = self.plane.to_canvas(self.own(at)).unwrap_or([-1e5, -1e5]);
        self.corner + egui::Vec2::from(on) * self.fit
    }

    pub fn to_layer(self, p: Pos2) -> [f32; 2] {
        let on = (p - self.corner) / self.fit;
        let inside =
            egui::Vec2::from(self.plane.to_layer(on.into()).unwrap_or([1e5, 1e5])) / self.size + vec2(0.5, 0.5);
        let c = self.crop;
        [c.left + inside.x * (1.0 - c.left - c.right), c.top + inside.y * (1.0 - c.top - c.bottom)]
    }

    /// A place in the layer's own pixels from its middle, on screen and back.
    fn from_middle(self, at: [f32; 2]) -> Pos2 {
        let on = self.plane.to_canvas(at).unwrap_or([-1e5, -1e5]);
        self.corner + egui::Vec2::from(on) * self.fit
    }

    fn to_middle(self, p: Pos2) -> [f32; 2] {
        self.plane.to_layer(((p - self.corner) / self.fit).into()).unwrap_or([0.0, 0.0])
    }

    /// How wide the whole picture is on screen, as large as it is there.
    fn whole_width(self, at: [f32; 2]) -> f32 {
        let c = self.crop;
        self.plane.scale_at(self.own(at)) * self.fit * self.size.x / (1.0 - c.left - c.right)
    }
}

fn inside(p: Pos2, line: &[Pos2]) -> bool {
    let crosses = |i: &usize| {
        let (a, b) = (line[*i], line[(i + 1) % line.len()]);
        (a.y > p.y) != (b.y > p.y) && p.x < (b.x - a.x) * (p.y - a.y) / (b.y - a.y) + a.x
    };
    (0..line.len()).filter(crosses).count() % 2 == 1
}

/// The nearest piece of a closed line, how far along it the nearest place is, and how far away.
fn nearest(p: Pos2, line: &[Pos2]) -> Option<(usize, f32, f32)> {
    let piece = |i: usize| {
        let (a, b) = (line[i], line[(i + 1) % line.len()]);
        let d = b - a;
        let k = ((p - a).dot(d) / d.length_sq().max(1e-6)).clamp(0.0, 1.0);
        (i, k, (a + d * k).distance(p))
    };
    (0..line.len()).map(piece).min_by(|a, b| a.2.total_cmp(&b.2))
}

/// A strip over the picture that says what to do.
fn advice(painter: &egui::Painter, text: &str) {
    let area = painter.clip_rect();
    let wide = (area.width() - 24.0).min(520.0);
    let strip = Rect::from_center_size(pos2(area.center().x, area.min.y + 22.0), vec2(wide, 28.0));
    painter.rect(strip, RADIUS, PANEL.gamma_multiply(0.94), Stroke::new(1.0, LINE), StrokeKind::Inside);
    write(painter, strip.shrink(5.0), text, 13.0, TEXT, Side::Center);
}

/// What a layer is called in a list: a text by what it says.
fn shown_name(l: &Layer) -> String {
    match &l.content {
        Content::Text { text, .. } => text.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(28).collect(),
        _ => layer_name(&l.name),
    }
}

fn dot(painter: &egui::Painter, p: Pos2, strong: bool) {
    let (size, fill) = if strong { (6.5, KEY) } else { (5.0, TEXT) };
    painter.circle(p, size, fill, Stroke::new(1.5, BACK));
}

impl App {
    pub(super) fn lay(&self, l: &Layer, rect: Rect, fit: f32) -> Option<Lay> {
        let (w, h) = self.worker.size_of(l.id)?;
        let plane = Plane::of(&self.project, l, self.time)?;
        let seen = l.scale.at(self.time) != 0.0 && w > 0.0 && h > 0.0;
        seen.then_some(Lay { plane, corner: rect.min, fit, size: vec2(w, h), crop: l.crop })
    }

    /// Takes a tool for the selected layer, or puts it away.
    pub(super) fn take(&mut self, tool: Tool) {
        let layer = self.current().map_or(0, |l| l.id);
        let State { width, soft, follower, with_size, .. } = self.hand;
        // The brush and the line mark the same thing together.
        let marking = matches!(tool, Tool::Sweep | Tool::Around) && self.hand.layer == layer;
        let gone = if marking { std::mem::take(&mut self.hand.gone) } else { Mark::default() };
        let gone_at = self.hand.gone_at;
        self.hand = State { tool, layer, width, soft, follower, with_size, gone, gone_at, ..State::default() };
        self.brush.on = false;
        if tool != Tool::None {
            self.playing = false;
        }
    }

    /// Keys that mean something else while a tool is held. True if one was used.
    pub(super) fn hand_keys(&mut self, ctx: &egui::Context) -> bool {
        if self.hand.tool == Tool::None {
            return false;
        }
        let pressed = |m: Modifiers, k: Key| ctx.input_mut(|i| i.consume_key(m, k));
        if pressed(Modifiers::NONE, Key::Escape) {
            self.take(Tool::None);
            return true;
        }
        let drawing = self.hand.tool == Tool::Points && !self.hand.points.is_empty();
        let back = (drawing || self.hand.picked.is_some())
            && (pressed(Modifiers::NONE, Key::Backspace) || pressed(Modifiers::NONE, Key::Delete));
        if drawing && (back || pressed(Modifiers::COMMAND, Key::Z)) {
            self.hand.points.pop();
            return true;
        }
        if let (true, Some(i)) = (back, self.hand.picked.take()) {
            self.remove_point(i);
        }
        back
    }

    /// Works with the tool that is held. False if there is none for this layer.
    pub(super) fn use_hand(&mut self, ui: &Ui, painter: &egui::Painter, r: &egui::Response, at: (Rect, f32)) -> bool {
        if self.hand.tool == Tool::None {
            return false;
        }
        let layer = self.current().filter(|l| l.id == self.hand.layer && !l.locked).cloned();
        let Some(l) = layer else {
            self.take(Tool::None);
            return false;
        };
        let Some(lay) = self.lay(&l, at.0, at.1).filter(|_| l.active(self.time)) else {
            advice(painter, t("انقل خط الوقت إلى داخل المقطع", "Move the playhead into the clip"));
            return true;
        };
        match self.hand.tool {
            Tool::None => return false,
            Tool::Points => self.put_points(ui, painter, r, &l, lay),
            Tool::Lasso => self.cut_out(ui, painter, r, &l, lay),
            Tool::Erase | Tool::Restore => self.rub(ui, painter, r, &l, lay, at.1),
            Tool::Target => self.mark(ui, painter, r, lay),
            Tool::Sweep | Tool::Around => self.mark_gone(ui, painter, r, &l, lay, at.1),
            Tool::Edit => return self.move_points(ui, painter, r, &l, lay),
            Tool::Route => return self.route(ui, painter, r, &l, lay),
            Tool::Form(i) => self.form(ui, painter, r, &l, lay, i),
        }
        true
    }

    fn mark(&mut self, ui: &Ui, painter: &egui::Painter, r: &egui::Response, lay: Lay) {
        let boxed =
            |a: [f32; 2], b: [f32; 2]| [a[0].min(b[0]), a[1].min(b[1]), (a[0] - b[0]).abs(), (a[1] - b[1]).abs()];
        if let (Some(line), now) = (self.trace(ui, r, lay), self.time) {
            let area = boxed(line[0], line[line.len() - 1]);
            let wide = lay.to_screen([area[0], area[1]]) - lay.to_screen([area[0] + area[2], area[1] + area[3]]);
            if wide.length() > 12.0 {
                self.hand.mark = Some((now, area));
            }
        }
        // While it is being drawn, then for as long as the playhead stays.
        let drawn = self.hand.points.first().zip(self.hand.points.last()).map(|(a, b)| boxed(*a, *b));
        let kept = self.hand.mark.filter(|m| (m.0 - self.time).abs() < 0.5 / self.project.fps as f32).map(|m| m.1);
        if let Some([x, y, w, h]) = drawn.or(kept) {
            let c = [[x, y], [x + w, y], [x + w, y + h], [x, y + h]].map(|p| lay.to_screen(p)).to_vec();
            painter.add(Shape::closed_line(c.clone(), Stroke::new(4.0, Color32::from_black_alpha(130))));
            painter.add(Shape::closed_line(c, Stroke::new(2.0, KEY)));
        }
        ui.ctx().set_cursor_icon(CursorIcon::Crosshair);
        let text = match (self.hand.mark, kept) {
            (None, _) => t("اسحب مربعًا حول العنصر الذي تريد تتبعه", "Drag a box around the thing to follow"),
            (Some(_), Some(_)) => {
                t("اختر من اليسار ما الذي يتبعه، ثم ابدأ", "Choose in the panel what goes along, then start")
            }
            // The box belongs to another moment.
            _ => t("يبدأ التتبع من اللحظة التي حددتَه فيها", "Following starts from the moment you marked it"),
        };
        advice(painter, text);
    }

    /// Following something in a video, in the inspector.
    pub(super) fn following(&mut self, ui: &mut Ui, l: &Layer) {
        let width = ui.available_width();
        let on = self.hand.tool == Tool::Target && self.hand.layer == l.id;
        let about = Tip(
            t("تتبع عنصر", "Follow something"),
            t(
                "حدّد شيئًا يتحرك في الفيديو، مثل وجه أو سيارة، ليتحرك معه نص أو صورة أو قناع",
                "Mark something that moves in the video, like a face or car, and a text, picture or mask moves with it",
            ),
            "",
        );
        if !on {
            hint(
                ui,
                t(
                    "يجعل نصًا أو صورة أو قناعًا يتحرك مع شيء في الفيديو",
                    "Makes a text, picture or mask move with something in the video",
                ),
            );
            if button(ui, Some(icons::TARGET), t("حدّد العنصر", "Mark it"), false, width, about).clicked() {
                self.take(Tool::Target);
            }
            return;
        }
        let Some((time, area)) = self.hand.mark else {
            hint(ui, t("اسحب مربعًا حوله على الصورة", "Drag a box around it on the picture"));
            if button(ui, Some(icons::CLOSE), t("إلغاء", "Cancel"), false, width, about).clicked() {
                self.take(Tool::None);
            }
            return;
        };
        let can = |o: &&Layer| {
            o.id != l.id && !matches!(o.content, Content::Audio { .. }) && o.start < l.end && o.end > l.start
        };
        // What lies on top first.
        let others: Vec<&Layer> = self.project.layers.iter().rev().filter(can).collect();
        let still = |f: &Option<u64>| f.is_none_or(|id| others.iter().any(|o| o.id == id));
        let usual = others.iter().find(|o| !o.is_media() && !matches!(o.content, Content::Image { .. })).map(|o| o.id);
        let mut follower = self.hand.follower.filter(still).unwrap_or(usual);
        let mask = if l.outline.is_some() {
            t("القناع الحر لهذا المقطع", "This clip's free mask")
        } else {
            t("قناع جديد حول العنصر", "A new mask around it")
        };
        let mut names: Vec<(Option<u64>, String)> = others.iter().map(|o| (Some(o.id), shown_name(o))).collect();
        names.push((None, mask.to_string()));
        if choose(ui, t("ما الذي يتبعه", "What goes along"), &mut follower, &names) {
            self.hand.follower = Some(follower);
        }
        switch(ui, t("يكبر ويصغر معه", "Grows and shrinks with it"), &mut self.hand.with_size);
        let about = Tip(
            t("ابدأ التتبع", "Start following"),
            t(
                "يبحث عنه قبل هذه اللحظة وبعدها في المقطع كله، ويتوقف حيث يختفي",
                "Looks for it before and after this moment in the whole clip, and stops where it is gone",
            ),
            "",
        );
        let free = self.work.is_none();
        ui.add_enabled_ui(free, |ui| {
            if button(ui, Some(icons::TARGET), t("ابدأ التتبع", "Start following"), true, width, about).clicked()
            {
                let ask = crate::follow::Ask { video: l.id, time, area, follower, size: self.hand.with_size };
                self.take(Tool::None);
                self.start_following(ask, ui.ctx().clone());
            }
        });
        let about = Tip(t("إلغاء", "Cancel"), t("يزيل المربع", "Removes the box"), "");
        if button(ui, Some(icons::CLOSE), t("إلغاء", "Cancel"), false, width, about).clicked() {
            self.take(Tool::None);
        }
    }

    fn mark_gone(&mut self, ui: &Ui, painter: &egui::Painter, r: &egui::Response, l: &Layer, lay: Lay, fit: f32) {
        let brush = self.hand.tool == Tool::Sweep;
        let wide = self.hand.width * fit;
        // In a video the thing is elsewhere at another moment.
        let moves = matches!(l.content, Content::Video { .. }) && l.freeze.is_none();
        let here = !moves || (self.hand.gone_at - self.time).abs() < 0.5 / self.project.fps as f32;
        if let Some(line) = self.trace(ui, r, lay) {
            if !here {
                self.hand.gone = Mark::default();
            }
            self.hand.gone_at = self.time;
            let screen: Vec<[f32; 2]> = line.iter().map(|p| lay.to_screen(*p).into()).collect();
            let mut few = outline::simplify(&screen, 0.7);
            few.truncate(4000);
            let points: Vec<[f32; 2]> = few.into_iter().map(|p| lay.to_layer(p.into())).collect();
            if brush {
                let width = (wide / lay.whole_width(line[line.len() / 2])).clamp(1e-4, 4.0);
                self.hand.gone.strokes.push(Wipe { points, width, soft: 0.0, restore: false });
            } else if points.len() > 2 {
                self.hand.gone.loops.push(points);
            }
        }
        let ink = ACCENT.gamma_multiply(0.5);
        let on_screen = |line: &[[f32; 2]]| line.iter().map(|p| lay.to_screen(*p)).collect::<Vec<Pos2>>();
        if here {
            for s in &self.hand.gone.strokes {
                let width = s.width * lay.whole_width(s.points[s.points.len() / 2]);
                match &on_screen(&s.points)[..] {
                    [one] => drop(painter.circle_filled(*one, width / 2.0, ink)),
                    line => drop(painter.add(Shape::line(line.to_vec(), Stroke::new(width, ink)))),
                }
            }
            for line in &self.hand.gone.loops {
                painter.add(Shape::closed_line(on_screen(line), Stroke::new(4.0, Color32::from_black_alpha(130))));
                painter.add(Shape::closed_line(on_screen(line), Stroke::new(2.0, ACCENT)));
            }
        }
        let drawn = if brush { Stroke::new(wide, ink) } else { Stroke::new(2.0, ACCENT) };
        painter.add(Shape::line(on_screen(&self.hand.points), drawn));
        if let Some(p) = r.hover_pos().filter(|_| brush) {
            painter.circle_stroke(p, wide / 2.0, Stroke::new(2.5, Color32::from_black_alpha(150)));
            painter.circle_stroke(p, wide / 2.0, Stroke::new(1.0, TEXT));
        }
        ui.ctx().set_cursor_icon(CursorIcon::Crosshair);
        let none = self.hand.gone == Mark::default();
        let text = match (none, here, brush) {
            (true, _, true) => {
                t("غطِّ العنصر كله بالفرشاة مع ظله", "Cover the whole thing with the brush, and its shadow")
            }
            (true, _, false) => t("اسحب خطًا حول العنصر مع ظله", "Drag a line around the thing, and its shadow"),
            (_, true, _) => t("أكمل التحديد، أو اضغط «احذفه»", "Mark more, or press Remove it"),
            _ => t("التحديد محفوظ للحظة التي رسمته فيها", "What you marked is kept for the moment you marked it"),
        };
        advice(painter, text);
    }

    /// Removing something from a picture or video, in the inspector.
    pub(super) fn removing(&mut self, ui: &mut Ui, l: &Layer) {
        let width = ui.available_width();
        let tool = self.hand.tool;
        let video = matches!(l.content, Content::Video { .. });
        hint(
            ui,
            t(
                "يحذف شيئًا ويملأ مكانه. الأنسب: سماء أو جدار أو عشب أو رمل. خلف وجه أو كتابة قد يبقى أثر",
                "Removes a thing and fills its place. Best on sky, walls, grass or sand. Behind a face or writing, traces may stay",
            ),
        );
        if video {
            hint(ui, t("في الفيديو يجب أن تكون الكاميرا ثابتة", "In a video the camera must stand still"));
        }
        row(ui, 32.0, |ui| {
            let half = (width - ui.spacing().item_spacing.x) / 2.0;
            let parts = [
                (
                    Tool::Sweep,
                    icons::BRUSH,
                    t("فرشاة", "Brush"),
                    t("غطِّ العنصر كله. الزيادة القليلة لا تضر", "Cover the whole thing. A little more does no harm"),
                ),
                (
                    Tool::Around,
                    icons::LASSO,
                    t("خط حوله", "Line around"),
                    t("اسحب خطًا يحيط بالعنصر", "Drag a line that goes around the thing"),
                ),
            ];
            for (one, icon, name, about) in parts {
                let on = tool == one;
                if button(ui, Some(icon), name, on, half, Tip(name, about, "")).clicked() {
                    self.take(if on { Tool::None } else { one });
                }
            }
        });
        if !matches!(tool, Tool::Sweep | Tool::Around) {
            return;
        }
        if tool == Tool::Sweep {
            number(ui, t("السماكة", "Width"), &mut self.hand.width, 2.0..=400.0, 60.0, "");
        }
        if self.hand.gone == Mark::default() {
            return;
        }
        let about = Tip(
            t("احذفه", "Remove it"),
            t(
                "ينشئ ملفًا جديدًا بلا هذا العنصر. ملفك الأصلي يبقى، ويمكنك التراجع",
                "Makes a new file without it. Your own file stays, and you can undo",
            ),
            "",
        );
        ui.add_enabled_ui(self.work.is_none(), |ui| {
            if button(ui, Some(icons::DELETE), t("احذفه", "Remove it"), true, width, about).clicked() {
                let (mark, at) = (std::mem::take(&mut self.hand.gone), self.hand.gone_at);
                self.take(Tool::None);
                let name = t("يحذف العنصر", "Removing it");
                self.start_work(l.id, crate::edited::Kind::Without(mark, at), name, ui.ctx().clone());
            }
        });
        let about = Tip(t("امسح التحديد", "Clear the marks"), t("لتحدده من جديد", "To mark it again"), "");
        if button(ui, Some(icons::RESET), about.0, false, width, about).clicked() {
            self.hand.gone = Mark::default();
        }
    }

    /// The layer whose erased parts should show faintly, to find what to bring back.
    pub(super) fn ghost(&self) -> Option<u64> {
        (self.hand.tool == Tool::Restore).then_some(self.hand.layer)
    }

    /// Adds to the line that is being drawn. Gives the line when the button is let go.
    fn trace(&mut self, ui: &Ui, r: &egui::Response, lay: Lay) -> Option<Vec<[f32; 2]>> {
        let pointer = ui.input(|i| i.pointer.interact_pos());
        let down = ui.input(|i| i.pointer.primary_down());
        if let Some(p) = pointer.filter(|_| down && r.is_pointer_button_down_on()) {
            // The pointer may have moved since the button went down.
            if let Some(from) = ui.input(|i| i.pointer.press_origin()).filter(|_| self.hand.points.is_empty()) {
                self.hand.points.push(lay.to_layer(from));
            }
            if self.hand.points.last().is_none_or(|q| lay.to_screen(*q).distance(p) > 1.5) {
                self.hand.points.push(lay.to_layer(p));
            }
            return None;
        }
        (!self.hand.points.is_empty()).then(|| std::mem::take(&mut self.hand.points))
    }

    fn cut_out(&mut self, ui: &Ui, painter: &egui::Painter, r: &egui::Response, l: &Layer, lay: Lay) {
        if let Some(line) = self.trace(ui, r, lay) {
            let screen: Vec<[f32; 2]> = line.iter().map(|p| lay.to_screen(*p).into()).collect();
            // Few enough points to change by hand later.
            let few = [3.5, 5.0, 8.0, 12.0].map(|far| outline::simplify(&screen, far));
            let mut few = few.iter().find(|f| f.len() <= 40).unwrap_or(&few[3]).clone();
            few.truncate(outline::MOST);
            if few.len() > 3 && Pos2::from(few[0]).distance(few[few.len() - 1].into()) < 12.0 {
                few.pop();
            }
            if few.len() < 3 {
                return self.note(t("ارسم خطًا حول الجزء الذي تريده", "Draw a line around the part you want"));
            }
            let points = few.into_iter().map(|p| lay.to_layer(p.into())).collect();
            let outline = Outline { points, smooth: true, feather: 2.0, ..Outline::default() };
            self.change(Command::SetOutline { id: l.id, outline: Some(outline) });
            return self.take(Tool::Edit);
        }
        let line: Vec<Pos2> = self.hand.points.iter().map(|p| lay.to_screen(*p)).collect();
        if let (Some(a), Some(b)) = (line.first(), line.last()) {
            painter.extend(Shape::dashed_line(&[*a, *b], Stroke::new(1.5, KEY), 5.0, 5.0));
        }
        painter.add(Shape::line(line, Stroke::new(2.0, KEY)));
        ui.ctx().set_cursor_icon(CursorIcon::Crosshair);
        advice(painter, t("اضغط واسحب حول الجزء الذي تريد إبقاءه", "Press and drag around the part to keep"));
    }

    fn rub(&mut self, ui: &Ui, painter: &egui::Painter, r: &egui::Response, l: &Layer, lay: Lay, fit: f32) {
        let restore = self.hand.tool == Tool::Restore;
        let on_screen = self.hand.width * fit;
        if let Some(line) = self.trace(ui, r, lay) {
            let screen: Vec<[f32; 2]> = line.iter().map(|p| lay.to_screen(*p).into()).collect();
            let mut few = outline::simplify(&screen, 0.7);
            few.truncate(4000);
            let whole = lay.whole_width(line[line.len() / 2]);
            let mut erased = l.erased.clone();
            erased.push(Wipe {
                points: few.into_iter().map(|p| lay.to_layer(p.into())).collect(),
                width: (on_screen / whole).clamp(1e-4, 4.0),
                soft: self.hand.soft,
                restore,
            });
            self.change(Command::SetErased { id: l.id, erased });
            self.flush();
        }
        let ink = if restore { KEY.gamma_multiply(0.45) } else { Color32::from_black_alpha(150) };
        let line: Vec<Pos2> = self.hand.points.iter().map(|p| lay.to_screen(*p)).collect();
        painter.add(Shape::line(line, Stroke::new(on_screen, ink)));
        if let Some(p) = r.hover_pos() {
            painter.circle_stroke(p, on_screen / 2.0, Stroke::new(2.5, Color32::from_black_alpha(150)));
            painter.circle_stroke(p, on_screen / 2.0, Stroke::new(1.0, TEXT));
            ui.ctx().set_cursor_icon(CursorIcon::Crosshair);
        }
        advice(
            painter,
            if restore {
                t(
                    "مرّر على الأجزاء الباهتة لترجعها. ‏Esc للخروج",
                    "Go over the faint parts to bring them back. Esc to finish",
                )
            } else {
                t("مرّر على ما تريد مسحه. ‏Esc للخروج", "Go over what to rub out. Esc to finish")
            },
        );
    }

    /// The eraser in the inspector.
    pub(super) fn eraser(&mut self, ui: &mut Ui, l: &Layer) {
        let width = ui.available_width();
        let tool = self.hand.tool;
        hint(ui, t("يمسح من الصورة، وملفك الأصلي لا يتغير", "Rubs out parts. Your own file does not change"));
        row(ui, 32.0, |ui| {
            let half = (width - ui.spacing().item_spacing.x) / 2.0;
            let about = Tip(
                t("امسح", "Erase"),
                t(
                    "مرّر الفرشاة على الصورة لتخفي ما تحتها طوال المقطع",
                    "Brush over the picture to hide parts for the whole clip",
                ),
                "",
            );
            let on = tool == Tool::Erase;
            if button(ui, Some(icons::ERASER), t("امسح", "Erase"), on, half, about).clicked() {
                self.take(if on { Tool::None } else { Tool::Erase });
            }
            let about = Tip(
                t("أرجع", "Restore"),
                t(
                    "يظهر الممسوح باهتًا، ومرّر الفرشاة عليه ليعود",
                    "Shows erased parts faintly. Brush over them to bring them back",
                ),
                "",
            );
            let on = tool == Tool::Restore;
            ui.add_enabled_ui(!l.erased.is_empty() || on, |ui| {
                if button(ui, Some(icons::BRUSH), t("أرجع", "Restore"), on, half, about).clicked() {
                    self.take(if on { Tool::None } else { Tool::Restore });
                }
            });
        });
        if !l.erased.is_empty() || matches!(tool, Tool::Erase | Tool::Restore) {
            number(ui, t("السماكة", "Width"), &mut self.hand.width, 2.0..=400.0, 60.0, "");
            let mut soft = self.hand.soft * 100.0;
            if number(ui, t("نعومة الحافة", "Soft edge"), &mut soft, 0.0..=100.0, 30.0, "%") {
                self.hand.soft = soft / 100.0;
            }
        }
        if !l.erased.is_empty() {
            let about = Tip(
                t("إزالة كل المسح", "Undo all erasing"),
                t("تعود الصورة كاملة كما كانت", "The whole picture comes back"),
                "",
            );
            if button(ui, Some(icons::RESET), t("أزل كل المسح", "Undo all erasing"), false, width, about).clicked()
            {
                self.take(Tool::None);
                self.change(Command::SetErased { id: l.id, erased: Vec::new() });
            }
        }
    }

    fn put_points(&mut self, ui: &Ui, painter: &egui::Painter, r: &egui::Response, l: &Layer, lay: Lay) {
        let mut line: Vec<Pos2> = self.hand.points.iter().map(|p| lay.to_screen(*p)).collect();
        let pointer = r.hover_pos();
        let near = |q: Option<&Pos2>| pointer.zip(q).is_some_and(|(p, q)| p.distance(*q) < 11.0);
        let enough = line.len() >= 3;
        let closing = enough && near(line.first());
        if let Some(p) = r.interact_pointer_pos().filter(|_| r.clicked()) {
            // A double click ends the shape too.
            if closing || (enough && near(line.last())) {
                let points = std::mem::take(&mut self.hand.points);
                let old = l.outline.clone().unwrap_or_default();
                let outline = Outline { points, keys: Vec::new(), ..old };
                self.change(Command::SetOutline { id: l.id, outline: Some(outline) });
                return self.take(Tool::Edit);
            }
            if !near(line.last()) && line.len() < outline::MOST {
                self.hand.points.push(lay.to_layer(p));
                line.push(p);
            }
        }
        for (i, q) in line.iter().enumerate() {
            dot(painter, *q, i == 0 && closing);
        }
        if let Some(p) = pointer {
            line.push(if closing { line[0] } else { p });
            ui.ctx().set_cursor_icon(if closing { CursorIcon::PointingHand } else { CursorIcon::Crosshair });
        }
        painter.add(Shape::line(line, Stroke::new(2.0, KEY)));
        advice(
            painter,
            match self.hand.points.len() {
                0 => t("انقر حول الجزء الذي تريد إظهاره", "Click around the part to show"),
                1 | 2 => {
                    t("أكمل وضع النقاط. ‏Backspace يزيل آخر نقطة", "Keep adding points. Backspace removes the last")
                }
                _ => t("انقر النقطة الأولى لإغلاق الشكل", "Click the first point to close the shape"),
            },
        );
    }

    /// Changes the points of the shape now. False when the pointer is used for something outside the shape.
    fn move_points(&mut self, ui: &Ui, painter: &egui::Painter, r: &egui::Response, l: &Layer, lay: Lay) -> bool {
        let Some(mut outline) = l.outline.clone() else {
            self.take(Tool::None);
            return false;
        };
        let now = outline.at(self.time);
        let dots: Vec<Pos2> = now.iter().map(|p| lay.to_screen(*p)).collect();
        let line: Vec<Pos2> = outline::line(&now, outline.smooth).into_iter().map(|p| lay.to_screen(p)).collect();
        let point_at = |p: Pos2| (0..dots.len()).rev().find(|i| dots[*i].distance(p) < 11.0);
        let edge_at = |p: Pos2| nearest(p, &line).filter(|e| e.2 < 9.0);
        // A miss by a little does not end the work.
        let far = |p: Pos2| nearest(p, &line).is_none_or(|e| e.2 > 26.0);
        let hover = r.hover_pos().or(r.interact_pointer_pos());

        let started = r.drag_started_by(egui::PointerButton::Primary);
        if let Some(p) = ui.input(|i| i.pointer.press_origin()).filter(|_| started) {
            self.playing = false;
            let point = point_at(p);
            if point.is_none() && !inside(p, &line) && far(p) {
                self.take(Tool::None);
                return false;
            }
            self.hand.picked = point;
            self.hand.held = Some(Held { point, from: lay.to_layer(p), points: now.clone() });
        }
        let frame = 0.5 / self.project.fps as f32;
        if r.clicked() || r.secondary_clicked() || r.double_clicked() {
            let Some(p) = r.interact_pointer_pos() else { return true };
            match (point_at(p), edge_at(p)) {
                (Some(i), _) if r.secondary_clicked() || r.double_clicked() => self.remove_point(i),
                (Some(i), _) => self.hand.picked = Some(i),
                (None, Some((i, k, _))) if r.clicked() && now.len() < outline::MOST => {
                    // The same place along the shape at every moment.
                    let (smooth, each) = (outline.smooth, if outline.smooth { outline::STEPS } else { 1 });
                    outline.each(|points| {
                        let line = outline::line(points, smooth);
                        let (a, b) = (line[i], line[(i + 1) % line.len()]);
                        points.insert(i / each + 1, [a[0] + (b[0] - a[0]) * k, a[1] + (b[1] - a[1]) * k]);
                    });
                    self.hand.picked = Some(i / each + 1);
                    self.change(Command::SetOutline { id: l.id, outline: Some(outline) });
                    return true;
                }
                _ if inside(p, &line) || !far(p) => self.hand.picked = None,
                _ => {
                    self.take(Tool::None);
                    return false;
                }
            }
        }
        if !r.dragged() {
            self.hand.held = None;
        }
        if let (Some(held), Some(p)) = (&self.hand.held, ui.input(|i| i.pointer.interact_pos())) {
            let to = lay.to_layer(p);
            let by = [to[0] - held.from[0], to[1] - held.from[1]];
            let mut points = held.points.clone();
            for (i, q) in points.iter_mut().enumerate() {
                if held.point.is_none_or(|one| one == i) {
                    *q = [(q[0] + by[0]).clamp(-5.0, 6.0), (q[1] + by[1]).clamp(-5.0, 6.0)];
                }
            }
            if points != now {
                outline.put(self.time, frame, points);
                self.change(Command::SetOutline { id: l.id, outline: Some(outline) });
            }
        }

        painter.add(Shape::closed_line(line.clone(), Stroke::new(3.5, Color32::from_black_alpha(120))));
        painter.add(Shape::closed_line(line.clone(), Stroke::new(1.5, KEY)));
        let over = hover.and_then(point_at);
        for (i, q) in dots.iter().enumerate() {
            dot(painter, *q, over == Some(i) || self.hand.picked == Some(i));
        }
        if let Some(p) = hover {
            ui.ctx().set_cursor_icon(if over.is_some() {
                CursorIcon::Grab
            } else if edge_at(p).is_some() {
                CursorIcon::Copy
            } else if inside(p, &line) {
                CursorIcon::Move
            } else {
                CursorIcon::Default
            });
        }
        advice(
            painter,
            t(
                "اسحب النقاط. انقر الخط لإضافة نقطة، ومرتين على نقطة لحذفها",
                "Drag the points. Click the line to add one, double-click one to remove it",
            ),
        );
        true
    }

    /// Draws the shape that a layer turns into, in the place where it will be.
    fn form(&mut self, ui: &Ui, painter: &egui::Painter, r: &egui::Response, l: &Layer, lay: Lay, i: usize) {
        if let Some(line) = self.trace(ui, r, lay) {
            let screen: Vec<[f32; 2]> = line.iter().map(|p| lay.to_screen(*p).into()).collect();
            let few = [3.0, 5.0, 8.0, 12.0].map(|far| outline::simplify(&screen, far));
            let mut few = few.iter().find(|f| f.len() <= 40).unwrap_or(&few[3]).clone();
            few.truncate(outline::MOST);
            if few.len() > 3 && Pos2::from(few[0]).distance(few[few.len() - 1].into()) < 12.0 {
                few.pop();
            }
            let points: Vec<[f32; 2]> = few.into_iter().map(|p| lay.to_middle(p.into())).collect();
            let reach = |c: usize| points.iter().map(|p| p[c].abs() * 2.0).fold(0.0, f32::max);
            let (width, height) = (reach(0).ceil(), reach(1).ceil());
            if points.len() < 3 || width < 8.0 || height < 8.0 {
                return self.note(t("ارسم شكلًا مغلقًا أكبر", "Draw a larger closed shape"));
            }
            let mut morphs = l.morphs.clone();
            if let Some(m) = morphs.get_mut(i) {
                let points = points.iter().map(|p| [p[0] / width + 0.5, p[1] / height + 0.5]).collect();
                m.into = Form::Drawn { points };
                (m.width, m.height) = (width.min(8192.0), height.min(8192.0));
                let after = m.t + m.seconds;
                self.change(Command::SetMorphs { id: l.id, morphs });
                self.seek(after.min(l.end - 1.0 / self.project.fps as f32));
            }
            return self.take(Tool::None);
        }
        let line: Vec<Pos2> = self.hand.points.iter().map(|p| lay.to_screen(*p)).collect();
        if let (Some(a), Some(b)) = (line.first(), line.last()) {
            painter.extend(Shape::dashed_line(&[*a, *b], Stroke::new(1.5, KEY), 5.0, 5.0));
        }
        painter.add(Shape::line(line.clone(), Stroke::new(4.0, Color32::from_black_alpha(120))));
        painter.add(Shape::line(line, Stroke::new(2.0, KEY)));
        ui.ctx().set_cursor_icon(CursorIcon::Crosshair);
        advice(painter, t("اضغط واسحب لترسم الشكل الذي يتحول إليه", "Press and drag to draw what it turns into"));
    }

    /// Draws the line that a text runs along, then changes its points. False when the pointer is used for
    /// something else.
    fn route(&mut self, ui: &Ui, painter: &egui::Painter, r: &egui::Response, l: &Layer, lay: Lay) -> bool {
        let Some(path) = l.text_path.clone().filter(|p| p.shape == PathShape::Drawn) else {
            if let Some(line) = self.trace(ui, r, lay) {
                let screen: Vec<[f32; 2]> = line.iter().map(|p| lay.to_screen(*p).into()).collect();
                let few = [4.0, 8.0, 14.0].map(|far| outline::simplify(&screen, far));
                let mut few = few.iter().find(|f| f.len() <= 14).unwrap_or(&few[2]).clone();
                few.truncate(outline::MOST);
                let long = few.windows(2).map(|w| Pos2::from(w[0]).distance(w[1].into())).sum::<f32>() > 20.0;
                if !long {
                    self.note(t("اسحب خطًا أطول ليمشي عليه النص", "Drag a longer line for the text to run along"));
                    return true;
                }
                let points = few.into_iter().map(|p| lay.to_middle(p.into())).collect();
                let path = TextPath { shape: PathShape::Drawn, points, flip: false, ..TextPath::default() };
                self.change(Command::SetTextPath { id: l.id, path: Some(path) });
                return true;
            }
            let line: Vec<Pos2> = self.hand.points.iter().map(|p| lay.to_screen(*p)).collect();
            painter.add(Shape::line(line.clone(), Stroke::new(4.0, Color32::from_black_alpha(120))));
            painter.add(Shape::line(line, Stroke::new(2.0, KEY)));
            ui.ctx().set_cursor_icon(CursorIcon::Crosshair);
            advice(painter, t("اضغط واسحب لترسم المسار", "Press and drag to draw the line"));
            return true;
        };
        let now = &path.points;
        let dots: Vec<Pos2> = now.iter().map(|p| lay.from_middle(*p)).collect();
        // As the text does, in a curve from the first point to the last.
        let line: Vec<Pos2> = outline::open_line(now).into_iter().map(|p| lay.from_middle(p)).collect();
        let point_at = |p: Pos2| (0..dots.len()).rev().find(|i| dots[*i].distance(p) < 11.0);
        // The last piece only closes the line.
        let edge_at = |p: Pos2| {
            let pieces = (0..line.len() - 1).filter_map(|i| nearest(p, &line[i..i + 2]).map(|e| (i, e.1, e.2)));
            pieces.min_by(|a, b| a.2.total_cmp(&b.2)).filter(|e| e.2 < 9.0)
        };
        let mut set = None;
        let started = r.drag_started_by(egui::PointerButton::Primary);
        let pressed = ui.input(|i| i.pointer.press_origin());
        if let Some(p) = pressed.filter(|_| started) {
            self.playing = false;
            let point = point_at(p);
            if point.is_none() && edge_at(p).is_none() {
                self.take(Tool::None);
                return false;
            }
            self.hand.picked = point;
            self.hand.held = Some(Held { point, from: lay.to_middle(p), points: now.clone() });
        }
        if let Some(p) = r.interact_pointer_pos().filter(|_| r.clicked() || r.double_clicked()) {
            match (point_at(p), edge_at(p)) {
                (Some(i), _) if r.double_clicked() => self.remove_point(i),
                (Some(i), _) => self.hand.picked = Some(i),
                (None, Some((i, ..))) if now.len() < outline::MOST => {
                    let mut points = now.clone();
                    points.insert(i / outline::STEPS + 1, lay.to_middle(p));
                    self.hand.picked = Some(i / outline::STEPS + 1);
                    set = Some(points);
                }
                _ => {
                    self.take(Tool::None);
                    return false;
                }
            }
        }
        if !r.dragged() {
            self.hand.held = None;
        }
        if let (Some(held), Some(p)) = (&self.hand.held, ui.input(|i| i.pointer.interact_pos())) {
            let to = lay.to_middle(p);
            let mut points = held.points.clone();
            for (i, q) in points.iter_mut().enumerate() {
                if held.point.is_none_or(|one| one == i) {
                    *q = [q[0] + to[0] - held.from[0], q[1] + to[1] - held.from[1]].map(|v| v.clamp(-2e4, 2e4));
                }
            }
            set = Some(points);
        }
        if let Some(points) = set.filter(|p| p != now) {
            self.change(Command::SetTextPath { id: l.id, path: Some(TextPath { points, ..path.clone() }) });
        }
        painter.add(Shape::line(line.clone(), Stroke::new(3.5, Color32::from_black_alpha(120))));
        painter.add(Shape::line(line.clone(), Stroke::new(1.5, KEY)));
        let hover = r.hover_pos().or(r.interact_pointer_pos());
        let over = hover.and_then(point_at);
        for (i, q) in dots.iter().enumerate() {
            dot(painter, *q, over == Some(i) || self.hand.picked == Some(i));
        }
        if let Some(p) = hover {
            ui.ctx().set_cursor_icon(match (over, edge_at(p)) {
                (Some(_), _) => CursorIcon::Grab,
                (_, Some(_)) => CursorIcon::Copy,
                _ => CursorIcon::Default,
            });
        }
        advice(
            painter,
            t(
                "اسحب النقاط. انقر الخط لإضافة نقطة، ومرتين على نقطة لحذفها",
                "Drag the points. Click the line to add one, double-click one to remove it",
            ),
        );
        true
    }

    fn remove_point(&mut self, i: usize) {
        let Some(l) = self.current() else { return };
        if self.hand.tool == Tool::Route {
            let (id, Some(mut path)) = (l.id, l.text_path.clone()) else { return };
            self.hand.picked = None;
            if path.points.len() <= 2 || i >= path.points.len() {
                return self.note(t("المسار يحتاج نقطتين على الأقل", "A line needs at least two points"));
            }
            path.points.remove(i);
            self.change(Command::SetTextPath { id, path: Some(path) });
            return;
        }
        let (id, Some(mut outline)) = (l.id, l.outline.clone()) else { return };
        self.hand.picked = None;
        if outline.points.len() <= 3 || i >= outline.points.len() {
            return self.note(t("الشكل يحتاج ثلاث نقاط على الأقل", "A shape needs at least three points"));
        }
        outline.each(|points| {
            points.remove(i);
        });
        self.change(Command::SetOutline { id, outline: Some(outline) });
    }

    /// The free mask in the inspector.
    pub(super) fn free_mask(&mut self, ui: &mut Ui, l: &Layer) {
        let width = ui.available_width();
        let tool = self.hand.tool;
        let about = Tip(
            t("ارسم قناعًا", "Draw a mask"),
            t(
                "انقر على الصورة لتضع نقاط الشكل، فيظهر ما بداخله فقط",
                "Click points on the picture to show only what is inside them",
            ),
            "",
        );
        let Some(mut o) = l.outline.clone() else {
            hint(ui, t("يُظهر جزءًا من المقطع بأي شكل ترسمه", "Shows part of the clip in any shape you draw"));
            let on = tool == Tool::Points;
            let text =
                if on { t("إلغاء الرسم", "Stop drawing") } else { t("ارسم قناعًا", "Draw a mask") };
            if button(ui, Some(icons::POINTS), text, on, width, about).clicked() {
                self.take(if on { Tool::None } else { Tool::Points });
            }
            let about = Tip(
                t("قص حر", "Cut out by hand"),
                t(
                    "اسحب خطًا حول شخص أو شيء ليبقى وحده، ثم عدّل نقاطه",
                    "Drag a line around a person or thing to keep only that, then adjust its points",
                ),
                "",
            );
            let on = tool == Tool::Lasso;
            if button(ui, Some(icons::LASSO), t("قص حر", "Cut out by hand"), on, width, about).clicked() {
                self.take(if on { Tool::None } else { Tool::Lasso });
            }
            return;
        };
        let on = tool == Tool::Edit;
        let text = if on { t("إنهاء التعديل", "Done") } else { t("عدّل النقاط", "Edit points") };
        let edit = Tip(
            t("تعديل النقاط", "Edit points"),
            t("تظهر نقاط الشكل على الصورة لتسحبها", "Shows the points on the picture so you can drag them"),
            "",
        );
        if button(ui, Some(icons::POINTS), text, on, width, edit).clicked() {
            self.take(if on { Tool::None } else { Tool::Edit });
        }
        let mut changed = switch(ui, t("حواف منحنية", "Curved edges"), &mut o.smooth);
        changed |= number(ui, t("نعومة الحافة", "Soft edge"), &mut o.feather, 0.0..=200.0, 0.0, "");
        changed |= switch(ui, t("اعكس القناع", "Invert"), &mut o.invert);

        let (now, near) = (self.time, 0.5 / self.project.fps as f32);
        let here = o.keys.iter().position(|k| (k.t - now).abs() < near);
        let mut go = None;
        row(ui, 30.0, |ui| {
            let about = Tip(
                t("مفتاح للشكل", "Shape keyframe"),
                t(
                    "ثبّت الشكل هنا، ثم انتقل إلى وقت آخر وعدّله ليتحرك بينهما",
                    "Fixes the shape here. Move in time and change it to animate between the two",
                ),
                "",
            );
            let text = if here.is_some() {
                t("احذف مفتاح الشكل", "Remove shape key")
            } else {
                t("ثبّت الشكل هنا", "Key the shape here")
            };
            if button(ui, Some(icons::KEY), text, here.is_some(), width - 72.0, about).clicked() {
                let points = o.at(now);
                match here {
                    Some(i) => {
                        o.keys.remove(i);
                        // The shape stays as it is when it stops moving.
                        o.points = points;
                    }
                    None => o.put_key(now, points),
                }
                changed = true;
            }
            let (before, after) = (
                o.keys.iter().rev().find(|k| k.t < now - near).map(|k| k.t),
                o.keys.iter().find(|k| k.t > now + near).map(|k| k.t),
            );
            // Time runs from left to right in every language.
            let mut arrows = [
                (icons::PREV, before, t("المفتاح السابق", "Previous key")),
                (icons::NEXT, after, t("المفتاح التالي", "Next key")),
            ];
            if rtl() {
                arrows.reverse();
            }
            for (icon, to, name) in arrows {
                if icon_if(ui, to.is_some(), icon, Tip(name, "", "")) {
                    go = to;
                }
            }
        });
        if changed {
            self.change(Command::SetOutline { id: l.id, outline: Some(o) });
        }
        if let Some(t) = go {
            self.seek(t);
        }
        let off = Tip(
            t("إزالة القناع الحر", "Remove the free mask"),
            t("يظهر المقطع كاملًا", "The whole clip shows again"),
            "",
        );
        if button(ui, Some(icons::DELETE), t("أزل القناع", "Remove the mask"), false, width, off).clicked() {
            self.take(Tool::None);
            self.change(Command::SetOutline { id: l.id, outline: None });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn screen_and_layer_places_match() {
        let mut l = Layer { flip_x: true, ..Layer::default() };
        (l.x.value, l.y.value, l.rotation.value, l.tilt_y.value, l.z.value) = (300.0, 200.0, 40.0, 25.0, 90.0);
        let lay = Lay {
            plane: Plane::of(&Project::default(), &l, 0.0).unwrap(),
            corner: pos2(20.0, 10.0),
            fit: 0.5,
            size: vec2(160.0, 90.0),
            crop: Crop { left: 0.2, top: 0.1, right: 0.0, bottom: 0.3 },
        };
        for p in [[0.0, 0.0], [1.3, -0.2], [0.5, 0.9]] {
            let [x, y] = lay.to_layer(lay.to_screen(p));
            assert!((x - p[0]).abs() < 1e-4 && (y - p[1]).abs() < 1e-4);
        }
        let square = [pos2(0.0, 0.0), pos2(10.0, 0.0), pos2(10.0, 10.0), pos2(0.0, 10.0)];
        assert!(inside(pos2(5.0, 5.0), &square) && !inside(pos2(15.0, 5.0), &square));
        assert_eq!(nearest(pos2(4.0, 12.0), &square), Some((2, 0.6, 2.0)));
    }
}
