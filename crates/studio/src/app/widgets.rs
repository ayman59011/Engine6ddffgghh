//! The parts that every panel is built from. They mirror themselves in Arabic.
use super::icons;
use super::lang::{layout, rtl, t};
use super::theme::*;
use eframe::egui::{
    self, pos2, vec2, Align, Align2, Color32, Galley, Id, Layout, Painter, Rect, Response, Sense, Stroke, StrokeKind,
    Ui,
};
use std::ops::RangeInclusive;
use std::sync::Arc;

pub fn galley(ctx: &egui::Context, s: &str, size: f32, color: Color32, wrap: f32) -> Arc<Galley> {
    let job = layout(ctx, s, size, color, wrap);
    ctx.fonts_mut(|f| f.layout_job(job))
}

#[derive(Clone, Copy, PartialEq)]
pub enum Side {
    /// Right in Arabic, left in English.
    Start,
    Center,
}

/// Draws text inside `rect`, cut with dots if it is too long.
pub fn write(painter: &Painter, rect: Rect, s: &str, size: f32, color: Color32, side: Side) {
    let ctx = painter.ctx().clone();
    let mut g = galley(&ctx, s, size, color, f32::INFINITY);
    if g.size().x > rect.width() {
        let mut chars: Vec<char> = s.chars().collect();
        while chars.len() > 1 && g.size().x > rect.width() {
            let extra = ((g.size().x - rect.width()) / g.size().x * chars.len() as f32).ceil().max(1.0) as usize;
            chars.truncate(chars.len().saturating_sub(extra).max(1));
            let short: String = chars.iter().collect::<String>().trim_end().to_string() + "…";
            g = galley(&ctx, &short, size, color, f32::INFINITY);
            if chars.len() == 1 {
                break;
            }
        }
    }
    place(painter, rect, g, side, color);
}

pub fn place(painter: &Painter, rect: Rect, g: Arc<Galley>, side: Side, color: Color32) {
    let size = g.size();
    let x = match side {
        Side::Center => rect.center().x - size.x / 2.0,
        Side::Start if rtl() => rect.max.x - size.x,
        Side::Start => rect.min.x,
    };
    // A right-aligned layout is placed by its right edge.
    let anchor = if g.job.halign == Align::RIGHT { x + size.x } else { x };
    painter.galley(pos2(anchor, rect.center().y - size.y / 2.0), g, color);
}

/// Wrapped text across the panel.
pub fn label(ui: &mut Ui, s: &str, size: f32, color: Color32) -> Response {
    let width = ui.available_width();
    let g = galley(ui.ctx(), s, size, color, width);
    let (rect, response) = ui.allocate_exact_size(vec2(width, g.size().y), Sense::hover());
    place(ui.painter(), rect, g, Side::Start, color);
    response
}

pub fn title(ui: &mut Ui, s: &str) {
    ui.add_space(4.0);
    label(ui, s, 15.0, TEXT);
}

pub fn hint(ui: &mut Ui, s: &str) {
    label(ui, s, 12.0, WEAK);
}

/// A line of widgets from the reading side.
pub fn row<R>(ui: &mut Ui, height: f32, add: impl FnOnce(&mut Ui) -> R) -> R {
    let layout = if rtl() { Layout::right_to_left(Align::Center) } else { Layout::left_to_right(Align::Center) };
    ui.allocate_ui_with_layout(vec2(ui.available_width(), height), layout, |ui| {
        ui.set_min_height(height);
        add(ui)
    })
    .inner
}

/// What a control is, what it does, and its shortcut.
#[derive(Clone, Copy)]
pub struct Tip(pub &'static str, pub &'static str, pub &'static str);

pub fn tip(response: Response, Tip(name, what, keys): Tip) -> Response {
    let draw = |ui: &mut Ui| {
        let ctx = ui.ctx().clone();
        let head = galley(&ctx, name, 14.0, TEXT, 250.0);
        let body = galley(&ctx, what, 12.5, WEAK, 250.0);
        let keys_g = galley(&ctx, keys, 11.5, ACCENT, 250.0);
        let gap = if keys.is_empty() { 0.0 } else { keys_g.size().x + 14.0 };
        let width = (head.size().x + gap).max(body.size().x);
        let (top, _) = ui.allocate_exact_size(vec2(width, head.size().y), Sense::hover());
        place(ui.painter(), top, head, Side::Start, TEXT);
        if !keys.is_empty() {
            let x = if rtl() { top.min.x + keys_g.size().x / 2.0 } else { top.max.x - keys_g.size().x / 2.0 };
            let at = Rect::from_center_size(pos2(x, top.center().y), keys_g.size());
            ui.painter().rect_filled(at.expand2(vec2(4.0, 0.0)), 4.0, ACCENT_SOFT);
            place(ui.painter(), at, keys_g, Side::Center, ACCENT);
        }
        if !what.is_empty() {
            let (below, _) = ui.allocate_exact_size(vec2(width, body.size().y), Sense::hover());
            place(ui.painter(), below, body, Side::Start, WEAK);
        }
    };
    if response.enabled() {
        response.on_hover_ui(draw)
    } else {
        response.on_disabled_hover_ui(draw)
    }
}

pub fn paint_icon(painter: &Painter, at: egui::Pos2, icon: char, size: f32, color: Color32) {
    painter.text(at, Align2::CENTER_CENTER, icon, icon_font(size), color);
}

pub fn icon_sized(ui: &mut Ui, icon: char, side: f32, on: bool, about: Tip) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(side, side), Sense::click());
    let color = if !ui.is_enabled() {
        FAINT.gamma_multiply(0.7)
    } else if on {
        ACCENT
    } else if response.hovered() {
        TEXT
    } else {
        WEAK
    };
    if on {
        ui.painter().rect_filled(rect, 6.0, ACCENT_SOFT);
    } else if response.hovered() {
        ui.painter().rect_filled(rect, 6.0, HOVER);
    }
    paint_icon(ui.painter(), rect.center(), icon, side * 0.62, color);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, about.0));
    tip(response, about)
}

pub fn icon_button(ui: &mut Ui, icon: char, on: bool, about: Tip) -> Response {
    icon_sized(ui, icon, 30.0, on, about)
}

/// An icon button that can be unavailable.
pub fn icon_if(ui: &mut Ui, enabled: bool, icon: char, about: Tip) -> bool {
    ui.add_enabled_ui(enabled, |ui| icon_button(ui, icon, false, about)).inner.clicked()
}

pub fn separator(ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(vec2(9.0, 20.0), Sense::hover());
    ui.painter().vline(rect.center().x, rect.y_range(), Stroke::new(1.0, LINE));
}

/// A button with an icon and words. `width` 0 fits the words.
pub fn button(ui: &mut Ui, icon: Option<char>, text: &str, main: bool, width: f32, about: Tip) -> Response {
    let color = if !ui.is_enabled() {
        FAINT
    } else if main {
        Color32::from_rgb(30, 12, 8)
    } else {
        TEXT
    };
    let words = galley(ui.ctx(), text, 13.5, color, f32::INFINITY);
    let gap = if icon.is_some() { 24.0 } else { 0.0 };
    let inner = words.size().x + gap;
    let size = vec2(if width > 0.0 { width } else { inner + 24.0 }, 32.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let fill = match (ui.is_enabled(), main, response.hovered()) {
        (false, ..) => RAISED.gamma_multiply(0.6),
        (_, true, false) => ACCENT,
        (_, true, true) => Color32::from_rgb(255, 132, 106),
        (_, false, false) => RAISED,
        (_, false, true) => HOVER,
    };
    ui.painter().rect_filled(rect, RADIUS, fill);
    let body = Rect::from_center_size(rect.center(), vec2(inner.min(rect.width() - 8.0), rect.height()));
    let (icon_x, words_rect) = if rtl() {
        (body.max.x - 9.0, Rect::from_min_max(body.min, pos2(body.max.x - gap, body.max.y)))
    } else {
        (body.min.x + 9.0, Rect::from_min_max(pos2(body.min.x + gap, body.min.y), body.max))
    };
    if let Some(icon) = icon {
        paint_icon(ui.painter(), pos2(icon_x, rect.center().y), icon, 17.0, color);
    }
    write(ui.painter(), words_rect, text, 13.5, color, Side::Start);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, text));
    tip(response, about)
}

/// A line of a menu. Closes the menu when clicked.
pub fn menu_item(ui: &mut Ui, icon: char, text: &str, keys: &str, enabled: bool) -> bool {
    let width = 232.0;
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, response) = ui.allocate_exact_size(vec2(width, 28.0), sense);
    let color = if enabled { TEXT } else { FAINT };
    if response.hovered() && enabled {
        ui.painter().rect_filled(rect, 6.0, HOVER);
    }
    let side = if rtl() { rect.max.x - 16.0 } else { rect.min.x + 16.0 };
    paint_icon(ui.painter(), pos2(side, rect.center().y), icon, 16.0, if enabled { WEAK } else { FAINT });
    write(ui.painter(), rect.shrink2(vec2(32.0, 0.0)), text, 13.0, color, Side::Start);
    let (at, align) = if rtl() {
        (rect.left_center() + vec2(8.0, 0.0), Align2::LEFT_CENTER)
    } else {
        (rect.right_center() - vec2(8.0, 0.0), Align2::RIGHT_CENTER)
    };
    ui.painter().text(at, align, keys, egui::FontId::proportional(11.0), FAINT);
    let clicked = response.clicked();
    if clicked {
        ui.close();
    }
    clicked
}

/// Choices side by side, one of them on.
pub fn segmented<T: PartialEq + Copy>(ui: &mut Ui, value: &mut T, options: &[(T, &str)]) -> bool {
    let (rect, whole) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::hover());
    ui.painter().rect_filled(rect, RADIUS, BACK);
    let w = rect.width() / options.len() as f32;
    let mut changed = false;
    for (i, (option, text)) in options.iter().enumerate() {
        let i = if rtl() { options.len() - 1 - i } else { i };
        let part = Rect::from_min_size(pos2(rect.min.x + i as f32 * w, rect.min.y), vec2(w, rect.height())).shrink(2.0);
        let response = ui.interact(part, whole.id.with(i), Sense::click());
        let on = *value == *option;
        if on {
            ui.painter().rect_filled(part, 6.0, HOVER);
        }
        let color = if on { TEXT } else { WEAK };
        write(ui.painter(), part.shrink2(vec2(3.0, 0.0)), text, 12.5, color, Side::Center);
        if response.clicked() && !on {
            *value = *option;
            changed = true;
        }
    }
    changed
}

/// A list that opens from a button.
pub fn choose<T: PartialEq + Clone>(ui: &mut Ui, name: &str, value: &mut T, options: &[(T, String)]) -> bool {
    let mut changed = false;
    row(ui, 30.0, |ui| {
        name_part(ui, name);
        let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::click());
        ui.painter().rect_filled(rect, 6.0, if response.hovered() { HOVER } else { RAISED });
        let now = options.iter().find(|o| o.0 == *value).map_or("", |o| o.1.as_str());
        write(ui.painter(), rect.shrink2(vec2(10.0, 0.0)), now, 13.0, TEXT, Side::Start);
        let x = if rtl() { rect.min.x + 12.0 } else { rect.max.x - 12.0 };
        paint_icon(ui.painter(), pos2(x, rect.center().y), icons::DROP, 12.0, WEAK);
        egui::Popup::menu(&response).width(rect.width()).show(|ui| {
            egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
                for (option, text) in options {
                    let on = option == value;
                    if menu_item(ui, if on { icons::CHECK } else { ' ' }, text, "", true) {
                        *value = option.clone();
                        changed = true;
                    }
                }
            });
        });
    });
    changed
}

const NAME: f32 = 92.0;

fn name_part(ui: &mut Ui, name: &str) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(NAME, 24.0), Sense::hover());
    write(ui.painter(), rect, name, 13.0, WEAK, Side::Start);
    response
}

/// A named number with a slider, a box to type in, and a button back to the usual value.
pub fn number(ui: &mut Ui, name: &str, value: &mut f32, range: RangeInclusive<f32>, usual: f32, unit: &str) -> bool {
    let before = *value;
    row(ui, 26.0, |ui| {
        name_part(ui, name);
        let (lo, hi) = (*range.start(), *range.end());
        let slider_width = (ui.available_width() - 62.0 - 20.0 - 14.0).max(20.0);
        let (rect, response) = ui.allocate_exact_size(vec2(slider_width, 22.0), Sense::click_and_drag());
        if let Some(p) = response.interact_pointer_pos() {
            // A little slack at both ends so that they are easy to reach.
            let k = ((p.x - rect.min.x - 5.0) / (rect.width() - 10.0)).clamp(0.0, 1.0);
            *value = lo + (hi - lo) * k;
            if (*value - usual).abs() < (hi - lo) * 0.012 {
                *value = usual;
            }
        }
        let x = |v: f32| rect.min.x + 5.0 + ((v - lo) / (hi - lo)).clamp(0.0, 1.0) * (rect.width() - 10.0);
        let y = rect.center().y;
        let line = |a: f32, b: f32| Rect::from_min_max(pos2(a.min(b), y - 1.5), pos2(a.max(b), y + 1.5));
        ui.painter().rect_filled(line(rect.min.x, rect.max.x), 2.0, HOVER);
        let active = response.hovered() || response.dragged();
        ui.painter().rect_filled(line(x(usual.clamp(lo, hi)), x(*value)), 2.0, ACCENT);
        ui.painter().circle_filled(pos2(x(*value), y), if active { 6.0 } else { 5.0 }, TEXT);

        let span = hi - lo;
        let decimals = if span > 20.0 { 0 } else { 2 };
        let drag = egui::DragValue::new(value)
            .speed(span / 400.0)
            .range(range)
            .max_decimals(decimals)
            .suffix(unit)
            .update_while_editing(false);
        ui.scope(|ui| {
            ui.spacing_mut().button_padding.y = 0.0;
            ui.add_sized([62.0, 24.0], drag);
        });
        let changed = (*value - usual).abs() > span * 1e-4;
        let (at, reset) =
            ui.allocate_exact_size(vec2(18.0, 22.0), if changed { Sense::click() } else { Sense::hover() });
        if changed {
            let color = if reset.hovered() { ACCENT } else { FAINT };
            paint_icon(ui.painter(), at.center(), icons::RESET, 13.0, color);
            let about =
                Tip(t("القيمة الأصلية", "Reset"), t("يعيد هذه القيمة إلى ما كانت عليه", "Puts this value back"), "");
            if tip(reset, about).clicked() {
                *value = usual;
            }
        }
    });
    *value != before
}

pub fn switch(ui: &mut Ui, name: &str, value: &mut bool) -> bool {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::click());
    write(ui.painter(), rect.shrink2(vec2(2.0, 0.0)), name, 13.0, WEAK, Side::Start);
    let x = if rtl() { rect.min.x + 18.0 } else { rect.max.x - 18.0 };
    let pill = Rect::from_center_size(pos2(x, rect.center().y), vec2(32.0, 18.0));
    ui.painter().rect_filled(pill, 9.0, if *value { ACCENT } else { HOVER });
    let knob = if *value { pill.max.x - 9.0 } else { pill.min.x + 9.0 };
    ui.painter().circle_filled(pos2(knob, pill.center().y), 6.5, TEXT);
    if response.clicked() {
        *value = !*value;
    }
    response.clicked()
}

/// A named colour, kept as `#rrggbb` or `#rrggbbaa`.
pub fn color(ui: &mut Ui, name: &str, value: &mut String) -> bool {
    row(ui, 26.0, |ui| {
        name_part(ui, name);
        swatch(ui, value)
    })
}

/// Where the colours of the brand are kept for every swatch.
pub fn brand_colors() -> Id {
    Id::unique("brand colours")
}

pub fn swatch(ui: &mut Ui, value: &mut String) -> bool {
    let [r, g, b, a] = studio_core::parse_color(value).unwrap_or([255; 4]);
    let mut c = Color32::from_rgba_unmultiplied(r, g, b, a);
    let mut changed = ui.color_edit_button_srgba(&mut c).changed();
    // The brand's own are one click away.
    let own: Vec<Color32> = ui.data(|d| d.get_temp(brand_colors())).unwrap_or_default();
    for shade in own {
        let (rect, response) = ui.allocate_exact_size(vec2(15.0, 22.0), Sense::click());
        ui.painter().circle(rect.center(), if response.hovered() { 7.5 } else { 6.5 }, shade, Stroke::new(1.0, LINE));
        let about = Tip(t("لون من هويتك", "A colour of your brand"), "", "");
        if tip(response, about).clicked() {
            c = Color32::from_rgba_unmultiplied(shade.r(), shade.g(), shade.b(), a);
            changed = true;
        }
    }
    if changed {
        let [r, g, b, a] = c.to_srgba_unmultiplied();
        *value = if a == 255 { format!("#{r:02x}{g:02x}{b:02x}") } else { format!("#{r:02x}{g:02x}{b:02x}{a:02x}") };
    }
    changed
}

/// A part of a panel that folds.
pub fn section(ui: &mut Ui, name: &str, open: bool, add: impl FnOnce(&mut Ui)) {
    let id = Id::unique(("section", name));
    let mut open = ui.data_mut(|d| *d.get_persisted_mut_or(id, open));
    ui.add_space(2.0);
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::click());
    ui.painter().hline(rect.x_range(), rect.min.y, Stroke::new(1.0, LINE));
    write(ui.painter(), rect, name, 14.0, TEXT, Side::Start);
    let x = if rtl() { rect.min.x + 8.0 } else { rect.max.x - 8.0 };
    paint_icon(ui.painter(), pos2(x, rect.center().y), if open { icons::FOLD } else { icons::DROP }, 13.0, WEAK);
    if response.clicked() {
        open = !open;
        ui.data_mut(|d| d.insert_persisted(id, open));
    }
    if open {
        add(ui);
        ui.add_space(6.0);
    }
}

/// Places for `count` cards, in rows from the reading side. Calls `draw` only for those on screen.
pub fn grid(ui: &mut Ui, count: usize, least: f32, height: f32, mut draw: impl FnMut(&mut Ui, usize, Rect, Response)) {
    let gap = 8.0;
    let width = ui.available_width();
    let columns = (((width + gap) / (least + gap)) as usize).max(1);
    let w = (width - gap * (columns - 1) as f32) / columns as f32;
    for first in (0..count).step_by(columns) {
        let (line, whole) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
        for c in 0..columns.min(count - first) {
            let place = if rtl() { columns - 1 - c } else { c };
            let min = pos2(line.min.x + place as f32 * (w + gap), line.min.y);
            let rect = Rect::from_min_size(min, vec2(w, height));
            if ui.is_rect_visible(rect) {
                let response = ui.interact(rect, whole.id.with(c), Sense::click_and_drag());
                draw(ui, first + c, rect, response);
            }
        }
    }
    ui.add_space(2.0);
}

/// A picture with its name below.
pub fn card(ui: &Ui, rect: Rect, response: &Response, picture: Option<&egui::TextureHandle>, name: &str, on: bool) {
    let top = Rect::from_min_max(rect.min, pos2(rect.max.x, rect.max.y - 22.0));
    ui.painter().rect_filled(top, RADIUS, BACK);
    if let Some(picture) = picture {
        fill_picture(ui.painter(), top, picture, RADIUS);
    }
    let edge = if on {
        ACCENT
    } else if response.hovered() {
        WEAK
    } else {
        LINE
    };
    ui.painter().rect_stroke(top, RADIUS, Stroke::new(if on { 2.0 } else { 1.0 }, edge), StrokeKind::Inside);
    let below = Rect::from_min_max(pos2(rect.min.x, top.max.y), rect.max);
    let color = if response.hovered() { TEXT } else { WEAK };
    write(ui.painter(), below, name, 12.0, color, Side::Center);
}

/// Covers `rect` with the middle of a picture.
pub fn fill_picture(painter: &Painter, rect: Rect, picture: &egui::TextureHandle, radius: u8) {
    let size = picture.resolution_vec2();
    let k = (rect.width() / size.x).max(rect.height() / size.y);
    let shown = rect.size() / (size * k);
    let uv = Rect::from_center_size(pos2(0.5, 0.5), shown);
    let shape = egui::epaint::RectShape::filled(rect, radius, Color32::WHITE).with_texture(picture.id(), uv);
    painter.add(shape);
}

/// A box that stands out, for notices.
pub fn notice<R>(ui: &mut Ui, fill: Color32, add: impl FnOnce(&mut Ui) -> R) -> R {
    egui::Frame::new().fill(fill).corner_radius(RADIUS).inner_margin(10.0).show(ui, add).inner
}

/// A graph with points to drag. All places are 0 to 1, from the left and from the bottom.
/// `stems` ties the points to the ends, as the handles of a curve. `mark` is a level worth showing.
/// Returns the point that moved and where the pointer took it.
pub fn graph(
    ui: &mut Ui,
    height: f32,
    points: &[[f32; 2]],
    curve: impl Fn(f32) -> f32,
    marks: &[f32],
    stems: bool,
) -> (Response, Option<(usize, [f32; 2])>) {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::click_and_drag());
    let inner = rect.shrink(9.0);
    let place = |[x, y]: [f32; 2]| pos2(inner.min.x + x * inner.width(), inner.max.y - y * inner.height());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, RADIUS, BACK);
    for m in marks {
        painter.line_segment([place([0.0, *m]), place([1.0, *m])], egui::Stroke::new(1.0, LINE));
    }
    let line: Vec<_> = (0..=80).map(|i| i as f32 / 80.0).map(|x| place([x, curve(x)])).collect();
    painter.add(egui::Shape::line(line, egui::Stroke::new(2.0, ACCENT)));

    let near = |p: egui::Pos2| {
        let far = |i: usize| place(points[i]).distance(p);
        (0..points.len()).min_by(|a, b| far(*a).total_cmp(&far(*b))).filter(|i| far(*i) < 16.0)
    };
    let held = response.id.with("held");
    if response.drag_started() {
        let at = ui.input(|i| i.pointer.press_origin()).and_then(near);
        ui.data_mut(|d| d.insert_temp(held, at));
    }
    let pointer = response.interact_pointer_pos();
    let active: Option<usize> = ui.data(|d| d.get_temp(held)).flatten().filter(|_| response.dragged());
    let over = active.or_else(|| response.hover_pos().and_then(near));
    for (i, p) in points.iter().enumerate() {
        if stems {
            let end = if i == 0 { [0.0, curve(0.0)] } else { [1.0, curve(1.0)] };
            painter.line_segment([place(end), place(*p)], egui::Stroke::new(1.0, WEAK));
        }
        painter.circle_filled(place(*p), if over == Some(i) { 6.5 } else { 5.0 }, TEXT);
    }
    let moved = active.zip(pointer).map(|(i, p)| {
        let x = ((p.x - inner.min.x) / inner.width()).clamp(0.0, 1.0);
        let y = ((inner.max.y - p.y) / inner.height()).clamp(0.0, 1.0);
        (i, [x, y])
    });
    (response, moved.filter(|(i, p)| points[*i] != *p))
}
