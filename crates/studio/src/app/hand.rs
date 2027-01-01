//! Tools that work on the picture of the selected clip itself: the points of its free mask.
use super::lang::{rtl, t};
use super::theme::*;
use super::widgets::*;
use super::{icons, App};
use eframe::egui::{self, pos2, vec2, Color32, CursorIcon, Key, Modifiers, Pos2, Rect, Shape, Stroke, StrokeKind, Ui};
use studio_core::*;

#[derive(Clone, Copy, PartialEq, Default, Debug)]
pub enum Tool {
    #[default]
    None,
    /// Each click puts a point of a new shape.
    Points,
    /// The points of the shape can be dragged.
    Edit,
}

#[derive(Default)]
pub struct State {
    pub tool: Tool,
    /// The layer that the tool was taken for.
    layer: u64,
    /// The shape being drawn, in fractions of the layer's whole picture.
    points: Vec<[f32; 2]>,
    /// The point that was touched last.
    picked: Option<usize>,
    held: Option<Held>,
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
    centre: Pos2,
    /// Size on screen of the part that is left by the crop, negative when flipped.
    size: egui::Vec2,
    turn: egui::emath::Rot2,
    crop: Crop,
}

impl Lay {
    pub fn to_screen(self, [x, y]: [f32; 2]) -> Pos2 {
        let c = self.crop;
        let inside = vec2((x - c.left) / (1.0 - c.left - c.right), (y - c.top) / (1.0 - c.top - c.bottom));
        self.centre + self.turn * ((inside - vec2(0.5, 0.5)) * self.size)
    }

    pub fn to_layer(self, p: Pos2) -> [f32; 2] {
        let c = self.crop;
        let inside = self.turn.inverse() * (p - self.centre) / self.size + vec2(0.5, 0.5);
        [c.left + inside.x * (1.0 - c.left - c.right), c.top + inside.y * (1.0 - c.top - c.bottom)]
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

fn dot(painter: &egui::Painter, p: Pos2, strong: bool) {
    let (size, fill) = if strong { (6.5, KEY) } else { (5.0, TEXT) };
    painter.circle(p, size, fill, Stroke::new(1.5, BACK));
}

impl App {
    pub(super) fn lay(&self, l: &Layer, rect: Rect, fit: f32) -> Option<Lay> {
        let (w, h) = self.worker.size_of(l.id)?;
        let t = self.time;
        let side = |flip: bool| l.scale.at(t) * fit * if flip { -1.0 } else { 1.0 };
        let size = vec2(w * side(l.flip_x), h * side(l.flip_y));
        (size.x != 0.0 && size.y != 0.0).then(|| Lay {
            centre: rect.min + vec2(l.x.at(t), l.y.at(t)) * fit,
            size,
            turn: egui::emath::Rot2::from_angle(l.rotation.at(t).to_radians()),
            crop: l.crop,
        })
    }

    /// Takes a tool for the selected layer, or puts it away.
    pub(super) fn take(&mut self, tool: Tool) {
        let layer = self.current().map_or(0, |l| l.id);
        self.hand = State { tool, layer, ..State::default() };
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
            Tool::Edit => return self.move_points(ui, painter, r, &l, lay),
        }
        true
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

    fn remove_point(&mut self, i: usize) {
        let Some(l) = self.current() else { return };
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
        let lay = Lay {
            centre: pos2(200.0, 100.0),
            size: vec2(-160.0, 90.0),
            turn: egui::emath::Rot2::from_angle(0.7),
            crop: Crop { left: 0.2, top: 0.1, right: 0.0, bottom: 0.3 },
        };
        // The middle of what the crop leaves is in the middle.
        assert!(lay.to_screen([0.6, 0.4]).distance(lay.centre) < 1e-3);
        for p in [[0.0, 0.0], [1.3, -0.2], [0.5, 0.9]] {
            let [x, y] = lay.to_layer(lay.to_screen(p));
            assert!((x - p[0]).abs() < 1e-5 && (y - p[1]).abs() < 1e-5);
        }
        let square = [pos2(0.0, 0.0), pos2(10.0, 0.0), pos2(10.0, 10.0), pos2(0.0, 10.0)];
        assert!(inside(pos2(5.0, 5.0), &square) && !inside(pos2(15.0, 5.0), &square));
        assert_eq!(nearest(pos2(4.0, 12.0), &square), Some((2, 0.6, 2.0)));
    }
}
