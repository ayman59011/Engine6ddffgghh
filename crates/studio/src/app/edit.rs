//! Text fields that put Arabic letters, words and the cursor in their places.
//! egui's own field draws right-to-left words in the wrong order.
use super::theme::*;
use super::widgets;
use cosmic_text::{
    Action, Attrs, Buffer, Color, Cursor, Edit as _, Editor, Family, FontSystem, Metrics, Motion, Selection, Shaping,
    SwashCache,
};
use eframe::egui::{self, vec2, Event, Id, Key, Rect, Sense, Stroke, StrokeKind, Ui};
use std::collections::HashMap;

pub struct Fields {
    fonts: FontSystem,
    cache: SwashCache,
    open: HashMap<Id, Field>,
}

struct Field {
    editor: Editor<'static>,
    /// The text as it was last seen outside, to notice changes made elsewhere.
    text: String,
    texture: Option<egui::TextureHandle>,
    drawn: Option<(String, Cursor, Selection, [usize; 2], bool)>,
}

pub struct Options<'a> {
    /// Lines shown; 1 makes Enter finish instead of adding a line.
    pub rows: usize,
    pub hint: &'a str,
    pub size: f32,
    /// Enter sends, Shift+Enter adds a line.
    pub send: bool,
}

impl Default for Options<'_> {
    fn default() -> Self {
        Self { rows: 1, hint: "", size: 14.0, send: false }
    }
}

pub struct Outcome {
    pub changed: bool,
    /// Enter was pressed in a field that it finishes.
    pub done: bool,
}

impl Fields {
    pub fn new() -> Self {
        let mut db = cosmic_text::fontdb::Database::new();
        db.load_font_data(include_bytes!("../../../../assets/Cairo.ttf").to_vec());
        db.load_system_fonts();
        let fonts = FontSystem::new_with_locale_and_db("ar".into(), db);
        Self { fonts, cache: SwashCache::new(), open: HashMap::new() }
    }

    pub fn show(&mut self, ui: &mut Ui, id: Id, text: &mut String, options: Options) -> Outcome {
        let scale = ui.ctx().pixels_per_point();
        let line = options.size * 1.75;
        let width = ui.available_width();
        let inner = ((width - 20.0) * scale).max(10.0);
        let metrics = Metrics::new(options.size * scale, line * scale);
        let fonts = &mut self.fonts;
        let attrs = Attrs::new().family(Family::Name("Cairo"));
        let field = self.open.entry(id).or_insert_with(|| Field {
            editor: Editor::new(Buffer::new(fonts, metrics)),
            text: String::from("\0"),
            texture: None,
            drawn: None,
        });
        if field.text != *text {
            field.editor.with_buffer_mut(|b| b.set_text(text, &attrs, Shaping::Advanced, None));
            let last = text.split('\n').next_back().map_or(0, str::len);
            field.editor.set_cursor(Cursor::new(text.matches('\n').count(), last));
            field.editor.set_selection(Selection::None);
            field.text = text.clone();
        }
        field.editor.with_buffer_mut(|b| b.set_metrics_and_size(metrics, Some(inner), None));
        field.editor.shape_as_needed(fonts, false);
        let lines = field.editor.with_buffer(|b| b.layout_runs().count());
        let most = if options.rows == 1 && !options.send { 1 } else { options.rows.max(8) };
        let height = line * lines.clamp(options.rows, most) as f32 + 12.0;

        let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
        let response = ui.interact(rect, id, Sense::click_and_drag()).on_hover_cursor(egui::CursorIcon::Text);
        if response.clicked() || response.drag_started() {
            response.request_focus();
        }
        let body = rect.shrink2(vec2(10.0, 6.0));
        let point = |p: egui::Pos2| (((p.x - body.min.x) * scale) as i32, ((p.y - body.min.y) * scale) as i32);
        if let Some((x, y)) = response.interact_pointer_pos().map(point) {
            let action = if response.double_clicked() {
                Action::DoubleClick { x, y }
            } else if response.dragged() && !response.drag_started() {
                Action::Drag { x, y }
            } else {
                Action::Click { x, y }
            };
            if response.double_clicked() || response.dragged() || response.clicked() {
                field.editor.action(fonts, action);
            }
        }
        let focused = ui.memory(|m| m.has_focus(id));
        let mut done = false;
        if focused {
            let filter =
                egui::EventFilter { tab: false, horizontal_arrows: true, vertical_arrows: true, escape: false };
            ui.memory_mut(|m| m.set_focus_lock_filter(id, filter));
            for event in ui.input(|i| i.events.clone()) {
                done |= handle(&mut field.editor, fonts, ui, event, &options);
            }
            if done {
                ui.memory_mut(|m| m.surrender_focus(id));
            }
        }
        field.editor.shape_as_needed(fonts, false);
        let now = field.editor.with_buffer(|b| b.lines.iter().map(|l| l.text()).collect::<Vec<_>>().join("\n"));
        let changed = now != *text;
        if changed {
            text.clone_from(&now);
            field.text = now;
        }

        ui.painter().rect_filled(rect, RADIUS, BACK);
        let edge = if focused { ACCENT } else { LINE };
        ui.painter().rect_stroke(rect, RADIUS, Stroke::new(1.0, edge), StrokeKind::Inside);
        if text.is_empty() && !focused {
            let g = widgets::galley(ui.ctx(), options.hint, options.size, FAINT, body.width());
            let top = Rect::from_min_size(body.min, vec2(body.width(), g.size().y.max(line)));
            widgets::place(ui.painter(), top, g, widgets::Side::Start, FAINT);
            return Outcome { changed, done };
        }
        let size = [(body.width() * scale) as usize, (body.height() * scale) as usize];
        let state = (field.text.clone(), field.editor.cursor(), field.editor.selection(), size, focused);
        if field.drawn.as_ref() != Some(&state) {
            let mut pixels = vec![egui::Color32::TRANSPARENT; size[0] * size[1]];
            let clear = Color::rgba(0, 0, 0, 0);
            let cursor = if focused { Color::rgb(ACCENT.r(), ACCENT.g(), ACCENT.b()) } else { clear };
            let picked = if focused { Color::rgba(140, 62, 48, 255) } else { clear };
            let ink = Color::rgb(TEXT.r(), TEXT.g(), TEXT.b());
            field.editor.draw(fonts, &mut self.cache, ink, cursor, picked, ink, |x, y, w, h, c| {
                for y in y.max(0)..(y + h as i32).min(size[1] as i32) {
                    for x in x.max(0)..(x + w as i32).min(size[0] as i32) {
                        let at = &mut pixels[y as usize * size[0] + x as usize];
                        *at = at.blend(egui::Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), c.a()));
                    }
                }
            });
            let image = egui::ColorImage::new(size, pixels);
            match &mut field.texture {
                Some(texture) => texture.set(image, egui::TextureOptions::NEAREST),
                None => field.texture = Some(ui.ctx().load_texture("field", image, egui::TextureOptions::NEAREST)),
            }
            field.drawn = Some(state);
        }
        if let Some(texture) = &field.texture {
            let uv = Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0));
            let at = Rect::from_min_size(body.min, vec2(size[0] as f32, size[1] as f32) / scale);
            ui.painter().image(texture.id(), at, uv, egui::Color32::WHITE);
        }
        Outcome { changed, done }
    }
}

/// Returns whether the event finishes the field.
fn handle(e: &mut Editor<'static>, fonts: &mut FontSystem, ui: &Ui, event: Event, options: &Options) -> bool {
    let single = options.rows == 1 && !options.send;
    let clean = |s: &str| if single { s.replace(['\r', '\n'], " ") } else { s.replace('\r', "") };
    match event {
        Event::Text(s) | Event::Ime(egui::ImeEvent::Commit(s)) => {
            e.delete_selection();
            e.insert_string(&clean(&s), None);
        }
        Event::Paste(s) => {
            e.delete_selection();
            e.insert_string(&clean(&s), None);
        }
        Event::Copy | Event::Cut => {
            if let Some(s) = e.copy_selection().filter(|s| !s.is_empty()) {
                ui.ctx().copy_text(s);
            }
            if matches!(event, Event::Cut) {
                e.delete_selection();
            }
        }
        Event::Key { key, pressed: true, modifiers, .. } => {
            let word = modifiers.command || modifiers.alt;
            let motion = match key {
                Key::ArrowLeft if word => Some(Motion::LeftWord),
                Key::ArrowRight if word => Some(Motion::RightWord),
                Key::ArrowLeft => Some(Motion::Left),
                Key::ArrowRight => Some(Motion::Right),
                Key::ArrowUp => Some(Motion::Up),
                Key::ArrowDown => Some(Motion::Down),
                Key::Home => Some(Motion::Home),
                Key::End => Some(Motion::End),
                _ => None,
            };
            if let Some(motion) = motion {
                if !modifiers.shift {
                    e.set_selection(Selection::None);
                } else if e.selection() == Selection::None {
                    e.set_selection(Selection::Normal(e.cursor()));
                }
                e.action(fonts, Action::Motion(motion));
                return false;
            }
            match key {
                Key::A if modifiers.command => {
                    let end = e.with_buffer(|b| {
                        Cursor::new(b.lines.len().saturating_sub(1), b.lines.last().map_or(0, |l| l.text().len()))
                    });
                    e.set_selection(Selection::Normal(Cursor::new(0, 0)));
                    e.set_cursor(end);
                }
                Key::Enter if single || (options.send && !modifiers.shift) => return true,
                Key::Enter => {
                    e.delete_selection();
                    e.action(fonts, Action::Enter);
                }
                Key::Backspace | Key::Delete => {
                    if !e.delete_selection() {
                        let back = key == Key::Backspace;
                        e.action(fonts, if back { Action::Backspace } else { Action::Delete });
                    }
                }
                _ => {}
            }
        }
        _ => {}
    }
    false
}
