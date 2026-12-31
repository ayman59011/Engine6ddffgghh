use super::App;
use eframe::egui::{self, pos2, vec2, Color32, Rect, Sense};
use studio_core::*;

const ROW: f32 = 24.0;
const NAMES: f32 = 130.0;

impl App {
    pub(super) fn timeline(&mut self, ui: &mut egui::Ui) {
        let duration = self.project.duration;
        let width = (ui.available_width() - NAMES - 12.0).max(100.0);
        let per_second = width / duration;
        let (ruler, scrub) = ui.allocate_exact_size(vec2(NAMES + width, 20.0), Sense::click_and_drag());
        let left = ruler.min.x + NAMES;
        if let Some(p) = scrub.interact_pointer_pos() {
            self.time = ((p.x - left) / per_second).clamp(0.0, duration);
            self.playing = false;
        }
        let step = [0.5, 1.0, 2.0, 5.0, 10.0, 30.0, 60.0].into_iter().find(|s| s * per_second >= 45.0).unwrap_or(120.0);
        let mut s = 0.0;
        while s <= duration {
            let x = left + s * per_second;
            ui.painter().text(
                pos2(x, ruler.min.y),
                egui::Align2::LEFT_TOP,
                format!("{s}s"),
                egui::FontId::proportional(11.0),
                Color32::GRAY,
            );
            s += step;
        }

        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            let layers = self.project.layers.clone();
            for layer in layers.iter().rev() {
                let (row, _) = ui.allocate_exact_size(vec2(NAMES + width, ROW), Sense::hover());
                let id = egui::Id::unique(("bar", layer.id));
                let name: String = layer.name.chars().take(18).collect();
                ui.painter().text(
                    row.left_center(),
                    egui::Align2::LEFT_CENTER,
                    name,
                    egui::FontId::proportional(13.0),
                    ui.visuals().text_color(),
                );
                let x = |t: f32| left + t.min(duration) * per_second;
                let bar = Rect::from_min_max(
                    pos2(x(layer.start), row.min.y + 3.0),
                    pos2(x(layer.end).max(x(layer.start) + 6.0), row.max.y - 3.0),
                );
                let colour = if self.selected == Some(layer.id) {
                    Color32::from_rgb(70, 130, 220)
                } else {
                    Color32::from_rgb(80, 80, 110)
                };
                ui.painter().rect_filled(bar, 4.0, colour);

                let body = ui.interact(bar, id, Sense::click_and_drag());
                let edge = |at: f32| Rect::from_center_size(pos2(at, bar.center().y), vec2(8.0, bar.height()));
                let first = ui
                    .interact(edge(bar.min.x), id.with("start"), Sense::drag())
                    .on_hover_cursor(egui::CursorIcon::ResizeHorizontal);
                let second = ui
                    .interact(edge(bar.max.x), id.with("end"), Sense::drag())
                    .on_hover_cursor(egui::CursorIcon::ResizeHorizontal);
                if body.clicked() || body.drag_started() || first.drag_started() || second.drag_started() {
                    self.selected = Some(layer.id);
                }
                let length = layer.end - layer.start;
                let (mut start, mut end) = (layer.start, layer.end);
                if first.dragged() {
                    start = (start + first.drag_delta().x / per_second).clamp(0.0, end - 0.05);
                } else if second.dragged() {
                    end = (end + second.drag_delta().x / per_second).clamp(start + 0.05, MAX_SECONDS);
                } else if body.dragged() {
                    start = (start + body.drag_delta().x / per_second).max(0.0);
                    end = start + length;
                }
                if (start, end) != (layer.start, layer.end) {
                    self.change(Command::UpdateLayer {
                        id: layer.id,
                        name: None,
                        content: None,
                        start: Some(start),
                        end: Some(end),
                        visible: None,
                        blend: None,
                    });
                }
                for prop in Prop::ALL {
                    for k in &layer.track(prop).keys {
                        ui.painter().circle_filled(pos2(x(k.t), bar.center().y), 3.5, Color32::from_rgb(255, 210, 80));
                    }
                }
            }
        });
        let x = left + self.time * per_second;
        let bottom = ui.min_rect().max.y;
        ui.painter().line_segment(
            [pos2(x, ruler.min.y), pos2(x, bottom)],
            egui::Stroke::new(1.5, Color32::from_rgb(255, 90, 90)),
        );
    }
}
