//! Clips in time. It runs from left to right in every language.
use super::lang::{layer_name, t};
use super::theme::*;
use super::widgets::*;
use super::{icons, inspector::look_of, library::file_of, lock, update, App, Kind};
use crate::rhythm;
use eframe::egui::{self, pos2, vec2, Color32, CursorIcon, Id, Pos2, Rect, Sense, Stroke, StrokeKind, Ui};
use studio_core::*;
use studio_render::audio::PEAKS_PER_SECOND;

/// Width of the row names.
const HEAD: f32 = 118.0;
/// Space before zero, so that the first moment can be reached easily.
const LEAD: f32 = 10.0;

pub struct State {
    /// Points for each second; 0 shows the whole project.
    zoom: f32,
    /// Seconds at the left edge.
    from: f32,
    snap: bool,
    /// Shows the beats of music and sticks to them.
    beats: bool,
    drag: Option<Drag>,
    /// Layer, the time a keyframe had, and where it is now.
    key: Option<(u64, f32, f32)>,
    /// Corner where a selection box began.
    boxed: Option<Pos2>,
}

impl Default for State {
    fn default() -> Self {
        Self { zoom: 0.0, from: 0.0, snap: true, beats: true, drag: None, key: None, boxed: None }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Part {
    Body,
    Start,
    End,
}

#[derive(Clone)]
struct Drag {
    part: Part,
    id: u64,
    pressed: Pos2,
    /// Time under the pointer at the start, which stays true while the view moves.
    time: f32,
    from: Vec<(u64, f32, f32)>,
}

/// Turns time into places on screen and back.
#[derive(Clone, Copy)]
struct Scale {
    left: f32,
    from: f32,
    per_second: f32,
}

impl Scale {
    fn x(&self, t: f32) -> f32 {
        self.left + LEAD + (t - self.from) * self.per_second
    }
    fn t(&self, x: f32) -> f32 {
        (x - self.left - LEAD) / self.per_second + self.from
    }
}

struct Row {
    id: u64,
    layers: Vec<Layer>,
    rect: Rect,
}

fn overlap(a: &Layer, b: &Layer) -> bool {
    a.start < b.end - 0.02 && b.start < a.end - 0.02
}

fn height(layers: &[Layer]) -> f32 {
    let has = |f: fn(&Content) -> bool| layers.iter().any(|l| f(&l.content));
    if has(|c| matches!(c, Content::Video { .. } | Content::Image { .. })) {
        54.0
    } else if has(|c| matches!(c, Content::Audio { .. })) {
        42.0
    } else {
        32.0
    }
}

impl App {
    pub(super) fn timeline(&mut self, ui: &mut Ui) {
        let full = ui.max_rect();
        ui.painter().hline(full.x_range(), full.min.y, Stroke::new(1.0, LINE));
        let (bar, rest) = full.split_top_bottom_at_y(full.min.y + 40.0);
        ui.scope_builder(egui::UiBuilder::new().max_rect(bar.shrink2(vec2(10.0, 4.0))), |ui| self.clip_tools(ui));
        let (ruler, lanes) = rest.split_top_bottom_at_y(rest.min.y + 24.0);

        let left = full.min.x + HEAD;
        let width = (full.max.x - left - LEAD - 30.0).max(100.0);
        let duration = self.project.duration;
        let whole = width / duration;
        let per_second = if self.timeline.zoom > 0.0 { self.timeline.zoom } else { whole };
        if self.timeline.zoom == 0.0 {
            self.timeline.from = 0.0;
        }
        if self.playing {
            let end = self.timeline.from + width / per_second;
            if self.time > end || self.time < self.timeline.from {
                self.timeline.from = self.time;
            }
        }
        let furthest = (duration.max(self.project.content_end()) - width / per_second * 0.5).max(0.0);
        self.timeline.from = self.timeline.from.clamp(0.0, furthest);
        self.timeline_wheel(ui, rest, whole, per_second, left);
        let scale = Scale { left, from: self.timeline.from, per_second };

        self.ruler(ui, ruler, scale);
        let mut rows = self.rows();
        ui.scope_builder(egui::UiBuilder::new().max_rect(lanes), |ui| {
            egui::ScrollArea::vertical().id_salt("rows").auto_shrink(false).show(ui, |ui| {
                let tall: f32 = rows.iter().map(|r| height(&r.layers) + 4.0).sum::<f32>() + 30.0;
                let size = vec2(ui.available_width(), tall.max(lanes.height()));
                let (space, _) = ui.allocate_exact_size(size, Sense::hover());
                let ground = Rect::from_min_max(pos2(left, space.min.y), space.max);
                let back = ui.interact(ground, Id::unique("lanes"), Sense::click_and_drag());
                let mut y = space.min.y + 4.0;
                for row in &mut rows {
                    let h = height(&row.layers);
                    row.rect = Rect::from_min_size(pos2(space.min.x, y), vec2(space.width(), h));
                    y += h + 4.0;
                }
                if rows.is_empty() {
                    let text = t("اسحب الملفات إلى هنا، أو أضف نصًا أو شكلًا", "Drag files here, or add text or a shape");
                    write(ui.painter(), ground, text, 13.5, FAINT, Side::Center);
                }
                for row in &rows {
                    self.row_head(ui, row);
                    let lane = Rect::from_min_max(pos2(left, row.rect.min.y), row.rect.max);
                    ui.painter().rect_filled(lane, 0, BACK.gamma_multiply(0.55));
                }
                let whole = ui.clip_rect();
                ui.set_clip_rect(whole.intersect(Rect::from_x_y_ranges(left..=full.max.x, whole.y_range())));
                for row in &rows {
                    for layer in &row.layers {
                        self.clip(ui, layer, row.rect, scale);
                    }
                }
                ui.set_clip_rect(whole);
                self.box_select(ui, &back, &rows, scale);
                self.follow_drag(ui, &rows, scale);
                back.context_menu(|ui| self.clip_menu(ui));
            });
        });
        self.drop_file(ui, lanes, scale);

        // The project's end, and the playhead over everything.
        let end = scale.x(duration);
        let after = Rect::from_min_max(pos2(end.max(left), ruler.min.y), full.max);
        if after.is_positive() {
            ui.painter().rect_filled(after, 0, Color32::from_black_alpha(70));
        }
        let x = scale.x(self.time);
        if x >= left {
            let line = ui.painter().with_clip_rect(Rect::from_min_max(pos2(left - 8.0, ruler.min.y), full.max));
            line.vline(x, ruler.min.y + 8.0..=full.max.y, Stroke::new(1.5, TEXT));
            let top = ruler.min.y + 4.0;
            let head = vec![
                pos2(x - 6.0, top),
                pos2(x + 6.0, top),
                pos2(x + 6.0, top + 7.0),
                pos2(x, top + 14.0),
                pos2(x - 6.0, top + 7.0),
            ];
            line.add(egui::Shape::convex_polygon(head, ACCENT, Stroke::NONE));
        }
    }

    /// Rows from the top of the picture down.
    fn rows(&self) -> Vec<Row> {
        let mut rows: Vec<Row> = Vec::new();
        for l in self.project.layers.iter().rev() {
            match rows.iter_mut().find(|r| r.id == l.row()) {
                Some(row) => row.layers.insert(0, l.clone()),
                None => rows.push(Row { id: l.row(), layers: vec![l.clone()], rect: Rect::NOTHING }),
            }
        }
        rows
    }

    fn clip_tools(&mut self, ui: &mut Ui) {
        row(ui, 32.0, |ui| {
            let any = !self.free().is_empty();
            let about =
                Tip(t("قص", "Split"), t("يقسم المقطع نصفين عند المؤشر", "Cuts the clip in two at the playhead"), "S");
            if icon_if(ui, !self.project.layers.is_empty(), icons::SPLIT, about) {
                self.split();
            }
            let about = Tip(t("حذف", "Delete"), t("يحذف المقاطع المحددة", "Removes the selected clips"), "Delete");
            if icon_if(ui, any, icons::DELETE, about) {
                self.delete(false);
            }
            let about = Tip(
                t("حذف وسد الفراغ", "Ripple delete"),
                t("يحذف المقطع ويقرّب ما بعده في نفس الصف", "Removes the clip and moves the next ones back"),
                "Shift+Delete",
            );
            if icon_if(ui, any, icons::RIPPLE, about) {
                self.delete(true);
            }
            let about = Tip(
                t("تكرار", "Duplicate"),
                t("ينسخ المقطع في صف جديد فوقه", "Copies the clip to a row above"),
                "Ctrl+D",
            );
            if icon_if(ui, any, icons::DUPLICATE, about) {
                self.duplicate();
            }
            let grouped = self.grouped();
            let about = Tip(
                if grouped { t("فك المجموعة", "Ungroup") } else { t("تجميع", "Group") },
                t(
                    "تُحدَّد المقاطع المجمّعة وتتحرك معًا. Alt مع النقر يحدد واحدًا منها",
                    "Grouped clips are selected and moved together. Alt and click selects one",
                ),
                if grouped { "Ctrl+Shift+G" } else { "Ctrl+G" },
            );
            ui.add_enabled_ui(self.selected.len() > 1, |ui| {
                if icon_button(ui, icons::GROUP, grouped, about).clicked() {
                    self.group(!grouped);
                }
            });
            separator(ui);
            let video =
                self.current().filter(|l| matches!(l.content, Content::Video { .. }) && !l.locked).map(|l| l.id);
            let media = self.current().filter(|l| l.is_media() && !l.locked).map(|l| (l.id, l.reverse));
            let about = Tip(
                t("تجميد الصورة", "Freeze frame"),
                t("يوقف الفيديو ثانيتين عند المؤشر ثم يكمل", "Holds the picture for 2 s, then goes on"),
                "",
            );
            if icon_if(ui, video.is_some(), icons::FREEZE, about) {
                if let Some(id) = video {
                    self.change(Command::Freeze { id, t: self.time, seconds: 2.0 });
                }
            }
            let about = Tip(t("عكس", "Reverse"), t("يشغّل المقطع من آخره إلى أوله", "Plays the clip backwards"), "");
            if icon_if(ui, media.is_some(), icons::REVERSE, about) {
                if let Some((id, on)) = media {
                    self.flag(id, Flags { reverse: Some(!on), ..Flags::default() });
                }
            }
            let about = Tip(
                t("فصل الصوت", "Detach sound"),
                t("يضع صوت الفيديو في صف مستقل", "Puts a video's sound on its own row"),
                "",
            );
            if icon_if(ui, video.is_some(), icons::DETACH, about) {
                if let Some(id) = video {
                    self.change(Command::DetachAudio { id });
                }
            }
            let about = Tip(
                t("مفتاح حركة", "Keyframe"),
                t("يثبّت المكان والحجم الآن لتبدأ الحركة منه", "Fixes place and size now, to animate from here"),
                "K",
            );
            if icon_if(ui, any, icons::KEY, about) {
                self.add_keys();
            }
            separator(ui);
            let about = Tip(
                t("الالتصاق", "Snapping"),
                t(
                    "تلتصق المقاطع ببعضها وبالمؤشر أثناء السحب. Alt يوقفه مؤقتًا",
                    "Clips stick to each other while dragging. Alt pauses it",
                ),
                "",
            );
            if icon_button(ui, icons::SNAP, self.timeline.snap, about).clicked() {
                self.timeline.snap = !self.timeline.snap;
            }
            let about = Tip(
                t("الإيقاع", "Beats"),
                t(
                    "يعرض ضربات الموسيقى نقاطًا على مقطعها، وتلتصق بها المقاطع أثناء السحب",
                    "Shows the beats as dots on the music, and clips stick to them while dragging",
                ),
                "",
            );
            if icon_button(ui, icons::BEAT, self.timeline.beats, about).clicked() {
                self.timeline.beats = !self.timeline.beats;
            }
            let about =
                Tip(t("تصغير الخط الزمني", "Zoom out"), t("أو Ctrl مع عجلة الماوس", "Or Ctrl and the mouse wheel"), "");
            let smaller = icon_button(ui, icons::ZOOM_OUT, false, about).clicked();
            let about =
                Tip(t("تكبير الخط الزمني", "Zoom in"), t("أو Ctrl مع عجلة الماوس", "Or Ctrl and the mouse wheel"), "");
            let bigger = icon_button(ui, icons::ZOOM_IN, false, about).clicked();
            if smaller || bigger {
                let whole = (ui.max_rect().width() - HEAD) / self.project.duration;
                let now = if self.timeline.zoom > 0.0 { self.timeline.zoom } else { whole };
                self.zoom_timeline(now * if bigger { 1.5 } else { 1.0 / 1.5 }, whole, self.time);
            }
            let about =
                Tip(t("عرض الكل", "Show all"), t("يعرض المشروع كاملًا في الخط الزمني", "Fits the whole project"), "");
            if icon_button(ui, icons::WIDTH, self.timeline.zoom == 0.0, about).clicked() {
                self.timeline.zoom = 0.0;
            }
        });
    }

    /// Changes the scale and keeps `around` where it is.
    fn zoom_timeline(&mut self, to: f32, whole: f32, around: f32) {
        let now = if self.timeline.zoom > 0.0 { self.timeline.zoom } else { whole };
        let new = to.clamp(whole * 0.5, 600.0);
        if new <= whole * 1.001 {
            self.timeline.zoom = 0.0;
            return;
        }
        self.timeline.from = around - (around - self.timeline.from) * now / new;
        self.timeline.zoom = new;
    }

    fn timeline_wheel(&mut self, ui: &Ui, area: Rect, whole: f32, per_second: f32, left: f32) {
        let Some(p) = ui.input(|i| i.pointer.hover_pos()).filter(|p| area.contains(*p)) else { return };
        let (zoom, scroll, shift) = ui.input(|i| (i.zoom_delta(), i.smooth_scroll_delta(), i.modifiers.shift));
        if zoom != 1.0 {
            let around = Scale { left, from: self.timeline.from, per_second }.t(p.x);
            self.zoom_timeline(per_second * zoom, whole, around);
        } else {
            let by = scroll.x + if shift { scroll.y } else { 0.0 };
            self.timeline.from = (self.timeline.from - by / per_second).max(0.0);
        }
    }

    fn ruler(&mut self, ui: &mut Ui, rect: Rect, scale: Scale) {
        let area = Rect::from_min_max(pos2(scale.left, rect.min.y), rect.max);
        let response = ui.interact(area, Id::unique("ruler"), Sense::click_and_drag());
        if let Some(p) = response.interact_pointer_pos() {
            self.playing = false;
            let fps = self.project.fps as f32;
            self.seek((scale.t(p.x) * fps).round() / fps);
        }
        ui.painter().rect_filled(rect, 0, PANEL);
        let painter = ui.painter_at(area);
        let steps = [0.1, 0.2, 0.5, 1.0, 2.0, 5.0, 10.0, 15.0, 30.0, 60.0];
        let step = steps.into_iter().find(|s| s * scale.per_second >= 58.0).unwrap_or(120.0);
        let parts = 5;
        let mut i = (scale.from / step * parts as f32).floor().max(0.0) as u32;
        loop {
            let t = i as f32 * step / parts as f32;
            let x = scale.x(t);
            if x > area.max.x {
                break;
            }
            let main = i % parts == 0;
            let tall = if main { 9.0 } else { 4.0 };
            painter.vline(x, rect.max.y - tall..=rect.max.y, Stroke::new(1.0, if main { FAINT } else { LINE }));
            if main {
                let text = if t >= 60.0 {
                    format!("{}:{:02}", t as u32 / 60, t as u32 % 60)
                } else if step < 1.0 {
                    format!("{t:.1}s")
                } else {
                    format!("{t:.0}s")
                };
                let at = pos2(x + 4.0, rect.min.y + 3.0);
                painter.text(at, egui::Align2::LEFT_TOP, text, egui::FontId::proportional(10.5), FAINT);
            }
            i += 1;
        }
    }

    fn row_head(&mut self, ui: &mut Ui, row: &Row) {
        let rect = Rect::from_min_size(row.rect.min, vec2(HEAD - 4.0, row.rect.height()));
        let Some(first) = row.layers.first() else { return };
        let on = row.layers.iter().any(|l| self.selected.contains(&l.id));
        ui.painter().rect_filled(rect.shrink2(vec2(4.0, 0.0)), 6, if on { HOVER } else { RAISED });
        let (icon, _) = look_of(&first.content);
        paint_icon(ui.painter(), pos2(rect.min.x + 18.0, rect.center().y), icon, 15.0, WEAK);
        let inner = Rect::from_min_max(pos2(rect.min.x + 30.0, rect.min.y), rect.max - vec2(6.0, 0.0));
        let layout = egui::Layout::left_to_right(egui::Align::Center);
        ui.scope_builder(egui::UiBuilder::new().id_salt(("head", row.id)).max_rect(inner).layout(layout), |ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            let seen = row.layers.iter().any(|l| l.visible);
            let about = Tip(t("إظهار وإخفاء", "Show and hide"), t("يخفي هذا الصف من الفيديو", "Hides this row"), "");
            if icon_sized(ui, if seen { icons::EYE } else { icons::EYE_OFF }, 24.0, !seen, about).clicked() {
                let hide = |l: &Layer| {
                    let mut c = update(l.id);
                    if let Command::UpdateLayer { visible, .. } = &mut c {
                        *visible = Some(!seen);
                    }
                    c
                };
                self.change_all(row.layers.iter().map(hide).collect());
            }
            let flag = |flags: Flags| {
                row.layers.iter().map(|l| Command::SetFlags { id: l.id, flags: flags.clone() }).collect()
            };
            let locked = row.layers.iter().all(|l| l.locked);
            let about = Tip(t("قفل الصف", "Lock row"), t("يمنع تغييره بالخطأ", "Keeps it from being changed"), "");
            if icon_sized(ui, if locked { icons::LOCK } else { icons::UNLOCK }, 24.0, locked, about).clicked() {
                self.change_all(flag(Flags { locked: Some(!locked), ..Flags::default() }));
            }
            if row.layers.iter().any(Layer::is_media) {
                let muted = row.layers.iter().all(|l| l.muted);
                let about = Tip(t("كتم الصف", "Mute row"), t("يوقف صوت هذا الصف", "Silences this row"), "");
                if icon_sized(ui, if muted { icons::MUTED } else { icons::SOUND }, 24.0, muted, about).clicked() {
                    self.change_all(flag(Flags { muted: Some(!muted), ..Flags::default() }));
                }
            }
        });
    }

    fn clip(&mut self, ui: &mut Ui, l: &Layer, row: Rect, scale: Scale) {
        let (x0, x1) = (scale.x(l.start), scale.x(l.end));
        let bar = Rect::from_min_max(pos2(x0, row.min.y), pos2(x1.max(x0 + 4.0), row.max.y)).shrink2(vec2(0.5, 1.0));
        let seen = ui.clip_rect();
        if bar.max.x < seen.min.x || bar.min.x > seen.max.x {
            return;
        }
        let on = self.selected.contains(&l.id);
        let (icon, shade) = look_of(&l.content);
        let dim = if l.visible { 1.0 } else { 0.4 };
        ui.painter().rect_filled(bar, 6, shade.gamma_multiply(dim));
        let painter = ui.painter().with_clip_rect(seen.intersect(bar));
        self.clip_picture(ui, &painter, l, bar, scale);

        // Dark corners show where the clip fades or a transition runs.
        let shadow = Color32::from_black_alpha(120);
        let ramp = |t: Option<Transition>, fade: f32| t.map_or(0.0, |t| t.seconds).max(fade) * scale.per_second;
        let (a, b) = (ramp(l.transition_in, l.fade_in), ramp(l.transition_out, l.fade_out));
        if a > 1.0 {
            let corner = vec![bar.left_top(), bar.left_top() + vec2(a, 0.0), bar.left_bottom()];
            painter.add(egui::Shape::convex_polygon(corner, shadow, Stroke::NONE));
        }
        if b > 1.0 {
            let corner = vec![bar.right_top() - vec2(b, 0.0), bar.right_top(), bar.right_bottom()];
            painter.add(egui::Shape::convex_polygon(corner, shadow, Stroke::NONE));
        }

        let name = match &l.content {
            Content::Text { text, .. } => text.replace('\n', " "),
            _ => layer_name(&l.name),
        };
        let begin = bar.min.x.max(seen.min.x);
        if bar.max.x - begin > 34.0 {
            let mut marks = vec![icon];
            marks.extend((l.group != 0).then_some(icons::GROUP));
            marks.extend(l.locked.then_some(icons::LOCK));
            marks.extend((l.muted && l.is_media()).then_some(icons::MUTED));
            marks.extend(l.reverse.then_some(icons::REVERSE));
            marks.extend(l.freeze.is_some().then_some(icons::FREEZE));
            let g = galley(ui.ctx(), &name, 11.5, TEXT, f32::INFINITY);
            let space = bar.max.x - begin - 12.0 - marks.len() as f32 * 15.0;
            let tag = vec2(marks.len() as f32 * 15.0 + 8.0 + g.size().x.min(space.max(0.0)), 17.0);
            let tall = bar.height() > 36.0;
            let y = if tall { bar.min.y + 2.0 } else { bar.center().y - 8.5 };
            let back = Rect::from_min_size(pos2(begin + 3.0, y), tag);
            if tall {
                painter.rect_filled(back, 4, Color32::from_black_alpha(130));
            }
            for (i, mark) in marks.iter().enumerate() {
                paint_icon(&painter, pos2(back.min.x + 10.0 + i as f32 * 15.0, back.center().y), *mark, 12.0, TEXT);
            }
            let words = Rect::from_min_max(pos2(back.min.x + marks.len() as f32 * 15.0 + 4.0, back.min.y), back.max);
            if words.width() > 12.0 {
                write(&painter, words, &name, 11.5, TEXT, Side::Center);
            }
        }
        if on {
            ui.painter().rect_stroke(bar, 6, Stroke::new(2.0, TEXT), StrokeKind::Inside);
        }

        let id = Id::unique(("clip", l.id));
        let body = ui.interact(bar, id, if l.locked { Sense::click() } else { Sense::click_and_drag() });
        let grip = (bar.width() / 4.0).min(9.0);
        let edge = |x0: f32| Rect::from_min_size(pos2(x0, bar.min.y), vec2(grip, bar.height()));
        let sense = if l.locked { Sense::hover() } else { Sense::drag() };
        let first = ui.interact(edge(bar.min.x), id.with("start"), sense);
        let second = ui.interact(edge(bar.max.x - grip), id.with("end"), sense);
        if !l.locked {
            for (r, x) in [(&first, bar.min.x + 3.0), (&second, bar.max.x - 3.0)] {
                if r.hovered() || r.dragged() {
                    ui.ctx().set_cursor_icon(CursorIcon::ResizeHorizontal);
                    ui.painter().vline(x, bar.y_range().shrink(6.0), Stroke::new(3.0, TEXT));
                }
            }
        }
        let add = ui.input(|i| i.modifiers.command || i.modifiers.shift);
        let alone = ui.input(|i| i.modifiers.alt);
        if body.clicked() || (body.secondary_clicked() && !on) {
            self.select(l.id, add, alone);
        }
        if body.double_clicked() && matches!(l.content, Content::Text { .. }) {
            self.inspector.write = true;
            self.seek(self.time.clamp(l.start, l.end - 0.01));
        } else if body.double_clicked() {
            self.open_sheet(l.id);
        }
        for (r, part) in [(&body, Part::Body), (&first, Part::Start), (&second, Part::End)] {
            if r.drag_started_by(egui::PointerButton::Primary) {
                if !self.selected.contains(&l.id) || (alone && l.group != 0) {
                    self.select(l.id, add, alone);
                } else {
                    // The dragged clip leads.
                    self.selected.retain(|s| *s != l.id);
                    self.selected.push(l.id);
                }
                let pressed = ui.input(|i| i.pointer.press_origin()).unwrap_or(bar.min);
                let ids = if part == Part::Body { self.free() } else { vec![l.id] };
                let from = ids.iter().filter_map(|id| self.project.layer(*id)).map(|l| (l.id, l.start, l.end));
                let from = from.collect();
                self.timeline.drag = Some(Drag { part, id: l.id, pressed, time: scale.t(pressed.x), from });
            }
        }
        body.context_menu(|ui| self.clip_menu(ui));
        if on && !l.locked {
            self.keys(ui, l, bar, scale);
        }
    }

    /// Thumbnails for videos and pictures, a waveform for anything with sound.
    fn clip_picture(&mut self, ui: &Ui, painter: &egui::Painter, l: &Layer, bar: Rect, scale: Scale) {
        let seen = painter.clip_rect();
        let Some(path) = file_of(l).map(str::to_string) else { return };
        let file = self.store.dir().join(&path);
        let sound = l.is_media();
        let video = matches!(l.content, Content::Video { .. });
        if !matches!(l.content, Content::Audio { .. }) {
            if let Some(f) = self.thumbs.facts(&file).filter(|f| f.height > 0) {
                let tall = if video { bar.height() - 13.0 } else { bar.height() };
                let wide = (tall * f.width as f32 / f.height as f32).clamp(12.0, 300.0);
                let count = if video { (f.seconds.ceil() as usize).clamp(1, 40) } else { 1 };
                let skipped = ((seen.min.x - bar.min.x) / wide).floor().max(0.0);
                let mut x = bar.min.x + skipped * wide;
                while x < bar.max.x.min(seen.max.x) {
                    let source = l.source_time(scale.t(x)).unwrap_or(0.0);
                    let index = ((source / f.seconds.max(0.01) * count as f32) as usize).min(count - 1);
                    if let Some(picture) = self.thumbs.file(&file, f.seconds, index, count) {
                        let tile = Rect::from_min_size(pos2(x, bar.min.y), vec2(wide, tall));
                        let dim = if l.visible { Color32::WHITE } else { Color32::from_white_alpha(90) };
                        let uv = Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0));
                        painter.image(picture.id(), tile, uv, dim);
                    }
                    x += wide;
                }
            }
        }
        if !sound || l.muted || l.freeze.is_some() {
            return;
        }
        let wave = self.wave(&path, ui.ctx());
        let wave = lock(&wave);
        let Some(peaks) = wave.as_ref().filter(|p| !p.is_empty()) else { return };
        let band = if video {
            Rect::from_min_max(pos2(bar.min.x, bar.max.y - 13.0), bar.max)
        } else {
            bar.shrink2(vec2(0.0, 3.0))
        };
        let line = Stroke::new(1.0, Color32::from_white_alpha(if video { 130 } else { 165 }));
        let mut x = bar.min.x.max(seen.min.x);
        while x < bar.max.x.min(seen.max.x) {
            let at = |x: f32| (l.source_time(scale.t(x)).unwrap_or(0.0) * PEAKS_PER_SECOND as f32) as usize;
            // The loudest moment under this line, so that none is missed when zoomed out.
            let (a, b) = (at(x), at(x + 2.0));
            let (a, b) = (a.min(b).min(peaks.len()), (a.max(b) + 1).min(peaks.len()));
            let peak = peaks[a.min(b)..b].iter().copied().fold(0.0, f32::max);
            let h = (peak * l.loudness(scale.t(x)) * l.fade(scale.t(x))).min(1.0) * band.height();
            if video {
                painter.vline(x, band.max.y - h..=band.max.y, line);
            } else {
                painter.vline(x, band.center().y - h / 2.0..=band.center().y + h / 2.0, line);
            }
            x += 2.0;
        }
        if !video && self.timeline.beats {
            let Some(Ok(beats)) = self.beats(&path, ui.ctx()) else { return };
            let times = rhythm::in_project(l, &beats);
            // Zoomed far out, the dots would be a line.
            let step = (9.0 * times.len() as f32 / ((l.end - l.start) * scale.per_second)).ceil().max(1.0);
            let step = (step as usize).next_power_of_two();
            for t in times.iter().step_by(step) {
                let x = scale.x(*t);
                if x >= seen.min.x && x <= seen.max.x {
                    painter.circle_filled(pos2(x, bar.max.y - 5.0), 2.3, KEY);
                }
            }
        }
    }

    /// Keyframes of the selected clip, which can be dragged in time.
    fn keys(&mut self, ui: &mut Ui, l: &Layer, bar: Rect, scale: Scale) {
        let mut times: Vec<f32> = Prop::ALL.iter().flat_map(|p| l.track(*p).keys.iter().map(|k| k.t)).collect();
        // The free mask moves with keyframes of its own.
        let shapes = l.outline.iter().flat_map(|o| &o.keys);
        times.extend(shapes.map(|k| k.t));
        // So do the changes of its shape.
        times.extend(l.morphs.iter().map(|m| m.t));
        times.sort_by(f32::total_cmp);
        times.dedup_by(|a, b| (*a - *b).abs() < 1e-3);
        for time in times {
            let moved = self.timeline.key.filter(|k| k.0 == l.id && (k.1 - time).abs() < 1e-3);
            let shown = moved.map_or(time, |k| k.2);
            let at = pos2(scale.x(shown), bar.max.y - 8.0);
            let response = ui.interact(
                Rect::from_center_size(at, vec2(14.0, 16.0)),
                Id::unique(("key", l.id, time.to_bits())),
                Sense::click_and_drag(),
            );
            let size = if response.hovered() || response.dragged() { 6.5 } else { 5.0 };
            let corners = [vec2(0.0, -size), vec2(size, 0.0), vec2(0.0, size), vec2(-size, 0.0)].map(|v| at + v);
            ui.painter().add(egui::Shape::convex_polygon(corners.to_vec(), KEY, Stroke::new(1.0, BACK)));
            if response.dragged() {
                let fps = self.project.fps as f32;
                let to = ui.input(|i| i.pointer.interact_pos()).map_or(time, |p| scale.t(p.x));
                self.timeline.key = Some((l.id, time, ((to * fps).round() / fps).max(0.0)));
            }
            if let (true, Some((_, from, to))) = (response.drag_stopped(), moved) {
                self.timeline.key = None;
                let has = |p: &&Prop| l.track(**p).keys.iter().any(|k| (k.t - from).abs() <= 1e-3);
                let commands = Prop::ALL.iter().filter(has);
                let commands = commands.map(|p| Command::MoveKeyframe { id: l.id, prop: *p, from, to });
                self.change_all(
                    commands.chain(shape_key(l, from, Some(to))).chain(morph_key(l, from, Some(to))).collect(),
                );
            }
            response.context_menu(|ui| {
                if menu_item(ui, icons::DELETE, t("احذف هذا المفتاح", "Remove this keyframe"), "", true) {
                    let commands = Prop::ALL.iter().map(|p| Command::RemoveKeyframe { id: l.id, prop: *p, t: time });
                    self.change_all(commands.chain(shape_key(l, time, None)).chain(morph_key(l, time, None)).collect());
                }
            });
            let about = Tip(
                t("مفتاح حركة", "Keyframe"),
                t("اسحبه لتغيير وقته، واضغط لتنتقل إليه", "Drag to change its time, click to go to it"),
                "",
            );
            if tip(response, about).clicked() {
                self.seek(time);
            }
        }
    }

    fn follow_drag(&mut self, ui: &Ui, rows: &[Row], scale: Scale) {
        let Some(drag) = self.timeline.drag.clone() else { return };
        let Some(p) = ui.input(|i| i.pointer.interact_pos()) else { return };
        let home = rows.iter().find(|r| r.layers.iter().any(|l| l.id == drag.id));
        let over = rows.iter().find(|r| r.rect.y_range().contains(p.y));
        let other = over.filter(|r| Some(r.id) != home.map(|h| h.id));
        let sideways = (p.y - drag.pressed.y).abs() > 12.0 && drag.part == Part::Body && drag.from.len() == 1;
        // Sound stays apart from pictures.
        let sound = |r: &Row| r.layers.iter().all(|l| matches!(l.content, Content::Audio { .. }));
        let clear = |r: &Row| {
            let moving = |f: &(u64, f32, f32)| self.project.layer(f.0);
            drag.from.iter().filter_map(moving).all(|a| !r.layers.iter().any(|b| a.id != b.id && overlap(a, b)))
        };
        let fits = other.filter(|r| home.is_some_and(|h| sound(h) == sound(r)) && clear(r));
        if !ui.input(|i| i.pointer.primary_down()) {
            self.timeline.drag = None;
            if sideways {
                if let Some(target) = fits {
                    self.change(Command::JoinRow { id: drag.id, with: target.layers.first().map(|l| l.id) });
                } else if over.is_none() && home.is_some_and(|h| h.layers.len() > 1) {
                    self.change(Command::JoinRow { id: drag.id, with: None });
                }
            }
            // A clip let go on top of another in its row would hide it, so it gets its own row.
            if drag.part == Part::Body {
                let all = &self.project.layers;
                let covers = |l: &&Layer| all.iter().any(|o| o.id != l.id && o.row() == l.row() && overlap(l, o));
                let moved = all.iter().filter(|l| drag.from.iter().any(|f| f.0 == l.id));
                let commands = moved.filter(covers).map(|l| Command::JoinRow { id: l.id, with: None }).collect();
                self.change_all(commands);
            }
            return;
        }
        if let (true, Some(target)) = (sideways, fits) {
            ui.painter().rect_stroke(target.rect, 4, Stroke::new(1.5, ACCENT), StrokeKind::Inside);
        }
        let Some((_, start, end)) = drag.from.iter().find(|f| f.0 == drag.id).copied() else { return };
        let moved = scale.t(p.x) - drag.time;
        let busy: Vec<u64> = drag.from.iter().map(|f| f.0).collect();
        let snapping = self.timeline.snap && !ui.input(|i| i.modifiers.alt);
        let beats = if snapping && self.timeline.beats { self.beat_times(ui.ctx()) } else { Vec::new() };
        // A song that is being moved does not stick to itself.
        let music =
            busy.iter().filter_map(|id| self.project.layer(*id)).any(|l| matches!(l.content, Content::Audio { .. }));
        let beats = if music { Vec::new() } else { beats };
        // Distance to the nearest edge worth sticking to.
        let near = |t: f32| {
            let others = self.project.layers.iter().filter(|l| !busy.contains(&l.id)).flat_map(|l| [l.start, l.end]);
            let marks = [0.0, self.project.duration, self.time]
                .into_iter()
                .chain(others)
                .chain(beats.iter().copied())
                .map(|s| s - t);
            marks.filter(|d| snapping && d.abs() * scale.per_second <= 8.0).min_by(|a, b| a.abs().total_cmp(&b.abs()))
        };
        // Trimming stops at the next clip of the row.
        let others = home.iter().flat_map(|r| &r.layers).filter(|l| l.id != drag.id);
        let (mut low, mut high) = (0.0f32, MAX_SECONDS);
        for l in others {
            if l.end <= start + 1e-3 {
                low = low.max(l.end);
            }
            if l.start >= end - 1e-3 {
                high = high.min(l.start);
            }
        }
        let mut stuck = None;
        let mut commands = Vec::new();
        let mut set = |id: u64, s: f32, e: f32| {
            let mut c = update(id);
            if let Command::UpdateLayer { start, end, .. } = &mut c {
                (*start, *end) = (Some(s), Some(e));
            }
            commands.push(c);
        };
        match drag.part {
            Part::Start => {
                let mut to = start + moved;
                if let Some(d) = near(to) {
                    to += d;
                    stuck = Some(to);
                }
                set(drag.id, to.clamp(low, (end - 0.05).max(low)), end);
            }
            Part::End => {
                let mut to = end + moved;
                if let Some(d) = near(to) {
                    to += d;
                    stuck = Some(to);
                }
                set(drag.id, start, to.clamp(start + 0.05, high.max(start + 0.05)));
            }
            Part::Body => {
                let mut by = moved;
                let pulls = [(start, near(start + by)), (end, near(end + by))];
                let best = pulls.iter().filter_map(|(edge, d)| Some((*edge, (*d)?)));
                if let Some((edge, d)) = best.min_by(|a, b| a.1.abs().total_cmp(&b.1.abs())) {
                    by += d;
                    stuck = Some(edge + by);
                }
                // The whole group stops when its first clip reaches zero.
                let first = drag.from.iter().map(|f| f.1).fold(f32::MAX, f32::min);
                by = by.max(-first);
                drag.from.iter().for_each(|(id, s, e)| set(*id, s + by, e + by));
            }
        }
        if let Some(t) = stuck {
            let y = ui.clip_rect().y_range();
            ui.painter().vline(scale.x(t), y, Stroke::new(1.0, KEY));
        }
        let same = |c: &Command| match c {
            Command::UpdateLayer { id, start: Some(s), end: Some(e), .. } => {
                self.project.layer(*id).is_some_and(|l| (l.start - s).abs() < 1e-4 && (l.end - e).abs() < 1e-4)
            }
            _ => false,
        };
        if !commands.iter().all(same) {
            self.change_all(commands);
        }
    }

    /// Dragging over empty space selects what the box touches.
    fn box_select(&mut self, ui: &Ui, back: &egui::Response, rows: &[Row], scale: Scale) {
        if back.clicked() {
            self.selected.clear();
            if let Some(p) = back.interact_pointer_pos() {
                self.playing = false;
                self.seek(scale.t(p.x));
            }
        }
        if back.drag_started_by(egui::PointerButton::Primary) {
            self.timeline.boxed = ui.input(|i| i.pointer.press_origin());
        }
        let Some(from) = self.timeline.boxed else { return };
        let Some(to) = ui.input(|i| i.pointer.interact_pos()) else { return };
        let area = Rect::from_two_pos(from, to);
        ui.painter().rect_filled(area, 2, ACCENT.gamma_multiply(0.15));
        ui.painter().rect_stroke(area, 2, Stroke::new(1.0, ACCENT), StrokeKind::Inside);
        let inside = |r: &Row, l: &&Layer| {
            let clip = Rect::from_x_y_ranges(scale.x(l.start)..=scale.x(l.end), r.rect.y_range());
            clip.intersects(area)
        };
        self.selected = rows.iter().flat_map(|r| r.layers.iter().filter(|l| inside(r, l)).map(|l| l.id)).collect();
        if !ui.input(|i| i.pointer.primary_down()) {
            self.whole_groups();
            self.timeline.boxed = None;
        }
    }

    /// A file dragged from the library lands at the time it is dropped on.
    fn drop_file(&mut self, ui: &Ui, lanes: Rect, scale: Scale) {
        if !egui::DragAndDrop::has_payload_of_type::<String>(ui.ctx()) {
            return;
        }
        let Some(p) = ui.input(|i| i.pointer.interact_pos()).filter(|p| lanes.contains(*p)) else { return };
        let at = scale.t(p.x).max(0.0);
        ui.painter().vline(scale.x(at), lanes.y_range(), Stroke::new(2.0, ACCENT));
        if ui.input(|i| i.pointer.any_released()) {
            if let Some(path) = egui::DragAndDrop::take_payload::<String>(ui.ctx()) {
                self.place(&path, Some(at));
            }
        }
    }

    /// What can be done with the selection, for the right mouse button.
    pub(super) fn clip_menu(&mut self, ui: &mut Ui) {
        let l = self.current().cloned();
        let any = !self.free().is_empty();
        if menu_item(ui, icons::SPLIT, t("قص عند المؤشر", "Split at playhead"), "S", !self.project.layers.is_empty())
        {
            self.split();
        }
        if menu_item(ui, icons::COPY, t("نسخ", "Copy"), "Ctrl+C", l.is_some()) {
            self.copy(ui.ctx());
            self.toast(Kind::Note, t("نُسخ. الصقه بـ Ctrl+V", "Copied. Paste with Ctrl+V"), None);
        }
        if menu_item(ui, icons::DUPLICATE, t("تكرار", "Duplicate"), "Ctrl+D", any) {
            self.duplicate();
        }
        let grouped = self.grouped();
        let (word, keys) = if grouped {
            (t("فك المجموعة", "Ungroup"), "Ctrl+Shift+G")
        } else {
            (t("تجميع", "Group"), "Ctrl+G")
        };
        if menu_item(ui, icons::GROUP, word, keys, self.selected.len() > 1) {
            self.group(!grouped);
        }
        let word = t("اربطها بطبقة تحكم", "Link to a control layer");
        if menu_item(ui, icons::LINK, word, "", any) {
            self.control();
        }
        if menu_item(ui, icons::DELETE, t("حذف", "Delete"), "Delete", any) {
            self.delete(false);
        }
        if menu_item(ui, icons::RIPPLE, t("حذف وسد الفراغ", "Delete and close gap"), "", any) {
            self.delete(true);
        }
        let Some(l) = l else { return };
        ui.separator();
        let lock_word = if l.locked { t("فتح القفل", "Unlock") } else { t("قفل", "Lock") };
        if menu_item(ui, icons::LOCK, lock_word, "", true) {
            self.flag(l.id, Flags { locked: Some(!l.locked), ..Flags::default() });
        }
        if l.is_media() {
            let word = if l.muted { t("تشغيل الصوت", "Unmute") } else { t("كتم الصوت", "Mute") };
            if menu_item(ui, icons::MUTED, word, "", any) {
                self.flag(l.id, Flags { muted: Some(!l.muted), ..Flags::default() });
            }
        }
        if matches!(l.content, Content::Video { .. }) {
            if menu_item(ui, icons::DETACH, t("فصل الصوت", "Detach sound"), "", any) {
                self.change(Command::DetachAudio { id: l.id });
            }
            if menu_item(ui, icons::FREEZE, t("تجميد الصورة هنا", "Freeze here"), "", any) {
                self.change(Command::Freeze { id: l.id, t: self.time, seconds: 2.0 });
            }
        }
        if menu_item(ui, icons::UP, t("صف للأمام", "Bring row forward"), "", true) {
            self.change(Command::MoveRow { id: l.id, by: 1 });
        }
        if menu_item(ui, icons::DOWN, t("صف للخلف", "Send row back"), "", true) {
            self.change(Command::MoveRow { id: l.id, by: -1 });
        }
        if menu_item(ui, icons::ROW_UP, t("انقله إلى صف مستقل", "Move to its own row"), "", any) {
            self.change(Command::JoinRow { id: l.id, with: None });
        }
    }
}

/// Moves the free mask's keyframe at `from`, or removes it.
fn morph_key(l: &Layer, from: f32, to: Option<f32>) -> Option<Command> {
    let here = |m: &Morph| (m.t - from).abs() <= 1e-3;
    l.morphs.iter().any(here).then(|| {
        let mut morphs = l.morphs.clone();
        match to {
            Some(to) => morphs.iter_mut().filter(|m| here(m)).for_each(|m| m.t = to),
            None => morphs.retain(|m| !here(m)),
        }
        Command::SetMorphs { id: l.id, morphs }
    })
}

fn shape_key(l: &Layer, from: f32, to: Option<f32>) -> Option<Command> {
    let mut outline = l.outline.clone()?;
    let i = outline.keys.iter().position(|k| (k.t - from).abs() <= 1e-3)?;
    let key = outline.keys.remove(i);
    outline.points.clone_from(&key.points);
    if let Some(t) = to {
        outline.put_key(t, key.points);
    }
    Some(Command::SetOutline { id: l.id, outline: Some(outline) })
}
