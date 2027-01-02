//! The welcome page: sizes for a new project, and earlier ones.
use super::lang::t;
use super::theme::*;
use super::widgets::*;
use super::{catalog, icons, topbar, App};
use crate::current;
use eframe::egui::{self, pos2, vec2, Rect, Sense, Stroke, StrokeKind, Ui};
use studio_core::Store;

impl App {
    pub(super) fn start_page(&mut self, ui: &mut Ui) {
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            let width = (ui.available_width() - 48.0).min(980.0);
            let side = (ui.available_width() - width) / 2.0;
            egui::Frame::new()
                .inner_margin(egui::Margin::symmetric(side.min(127.0) as i8, 28))
                .show(ui, |ui| self.start_body(ui));
        });
    }

    fn start_body(&mut self, ui: &mut Ui) {
        row(ui, 56.0, |ui| {
            let (rect, _) = ui.allocate_exact_size(vec2(52.0, 52.0), Sense::hover());
            topbar::logo(ui.painter(), rect);
            ui.add_space(8.0);
            let (words, _) = ui.allocate_exact_size(vec2(360.0, 52.0), Sense::hover());
            let (top, below) = words.split_top_bottom_at_fraction(0.56);
            write(ui.painter(), top, "Motion Studio", 24.0, TEXT, Side::Start);
            let line = t("فيديو وصور وتصميم متحرك، بمساعدة Claude", "Video, pictures and motion, with Claude's help");
            write(ui.painter(), below, line, 13.0, WEAK, Side::Start);
        });
        ui.add_space(20.0);
        row(ui, 34.0, |ui| {
            let go_on =
                Tip(t("متابعة", "Continue"), t("يعود إلى آخر مشروع عملت عليه", "Back to your latest project"), "");
            if button(ui, Some(icons::PLAY), t("متابعة آخر مشروع", "Continue latest project"), true, 0.0, go_on)
                .clicked()
            {
                self.start = false;
            }
            let open = Tip(
                t("فتح ملف", "Open file"),
                t("يفتح ملف مشروع من جهازك", "Opens a project from your computer"),
                "Ctrl+O",
            );
            if button(ui, Some(icons::OPEN), t("فتح ملف", "Open file"), false, 0.0, open).clicked() {
                self.open_dialog(ui.ctx());
            }
            let (word, about) = ("العربية / English", t("يبدّل لغة التطبيق", "Changes the app's language"));
            if button(ui, Some(icons::GLOBE), word, false, 0.0, Tip(t("اللغة", "Language"), about, "")).clicked() {
                self.set_language(!self.settings.english);
            }
            if self.export.is_some() {
                self.export_progress(ui);
            }
        });
        ui.add_space(22.0);
        title(ui, t("فيديو جديد", "New video"));
        hint(ui, t("اختر المقاس حسب المكان الذي ستنشر فيه", "Pick the size for where it will be shown"));
        ui.add_space(4.0);
        let video = size_cards(ui, &catalog::sizes()).map(|s| (s, false));
        ui.add_space(14.0);
        title(ui, t("تصميم جديد", "New design"));
        let about = t(
            "عروض ووثائق من عدة صفحات، تُحفظ PDF أو صورًا وجاهزة للطباعة",
            "Slides and documents of several pages, saved as PDF or pictures, ready to print",
        );
        hint(ui, about);
        ui.add_space(4.0);
        let design = size_cards(ui, &catalog::designs()).map(|s| (s, true));
        if let Some(((w, h), design)) = video.or(design) {
            self.create(w, h, design);
        }
        ui.add_space(14.0);
        title(ui, t("المشاريع السابقة", "Earlier projects"));
        let now = ui.input(|i| i.time);
        if self.library.recent.as_ref().is_none_or(|(when, _)| now - when > 3.0) {
            let read = |path: std::path::PathBuf| {
                let store = Store { path };
                let project = store.load().ok()?;
                let changed = std::fs::metadata(&store.path).and_then(|m| m.modified()).ok();
                Some((store, project, changed))
            };
            self.library.recent = Some((now, current::recent().into_iter().filter_map(read).collect()));
        }
        let recent = self.library.recent.take().unwrap_or_default();
        if recent.1.is_empty() {
            hint(ui, t("ستظهر مشاريعك هنا", "Your projects will appear here"));
        }
        let mut open = None;
        grid(ui, recent.1.len(), 176.0, 136.0, |ui, i, rect, response| {
            let (store, project, changed) = &recent.1[i];
            let key = format!("project:{}:{changed:?}", store.path.display());
            let (base, rest) = (store.dir().to_path_buf(), project.duration * 0.4);
            let picture = self.thumbs.design(ui.ctx(), &key, rest, false, || project.with_whole_paths(&base));
            card(ui, rect, &response, picture, &project.name, false);
            if response.on_hover_text(store.path.display().to_string()).clicked() {
                open = Some(store.path.clone());
            }
        });
        self.library.recent = Some(recent);
        if let Some(path) = open {
            self.open(path);
            self.start = false;
        }
    }
}

/// Sizes to begin with. Returns the one that was clicked.
fn size_cards(ui: &mut Ui, sizes: &[(u32, u32, &str, &str)]) -> Option<(u32, u32)> {
    let mut chosen = None;
    grid(ui, sizes.len(), 176.0, 150.0, |ui, i, rect, response| {
        let (w, h, name, use_) = sizes[i];
        let hot = response.hovered();
        ui.painter().rect_filled(rect, 12, if hot { HOVER } else { PANEL });
        let edge = if hot { ACCENT } else { LINE };
        ui.painter().rect_stroke(rect, 12, Stroke::new(1.0, edge), StrokeKind::Inside);
        let k = 58.0 / w.max(h) as f32;
        let frame = Rect::from_center_size(pos2(rect.center().x, rect.min.y + 46.0), vec2(w as f32, h as f32) * k);
        ui.painter().rect_filled(frame, 5, if hot { ACCENT_SOFT } else { RAISED });
        ui.painter().rect_stroke(frame, 5, Stroke::new(1.5, if hot { ACCENT } else { WEAK }), StrokeKind::Inside);
        paint_icon(ui.painter(), frame.center(), icons::PLUS, 18.0, if hot { ACCENT } else { WEAK });
        let line =
            |y: f32| Rect::from_center_size(pos2(rect.center().x, rect.min.y + y), vec2(rect.width() - 12.0, 20.0));
        write(ui.painter(), line(94.0), name, 14.5, TEXT, Side::Center);
        write(ui.painter(), line(114.0), use_, 12.0, WEAK, Side::Center);
        write(ui.painter(), line(132.0), &format!("{w}×{h}"), 11.5, FAINT, Side::Center);
        if response.clicked() {
            chosen = Some((w, h));
        }
    });
    chosen
}
