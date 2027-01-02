//! The collage part of the media section: pick pictures, choose an arrangement, drag one onto another.
use super::lang::t;
use super::theme::*;
use super::widgets::*;
use super::{icons, App};
use crate::collage::{self, Cell};
use crate::facts::Facts;
use eframe::egui::{self, pos2, vec2, Color32, Rect, Sense, Stroke, StrokeKind, Ui};
use std::path::PathBuf;
use studio_core::*;
use studio_render::media;

pub struct State {
    gap: f32,
    round: f32,
    /// The picture that is being dragged to another's place.
    held: Option<u64>,
}

impl Default for State {
    fn default() -> Self {
        Self { gap: 1.5, round: 0.0, held: None }
    }
}

impl App {
    /// The selected pictures and videos, if they can be a collage.
    pub(super) fn collage_ids(&self) -> Vec<u64> {
        let chosen = self.project.layers.iter().filter(|l| self.selected.contains(&l.id) && !l.locked);
        let ids: Vec<u64> = chosen.filter(|l| collage::file(l).is_some()).map(|l| l.id).collect();
        if (2..=collage::MOST).contains(&ids.len()) {
            ids
        } else {
            Vec::new()
        }
    }

    pub(super) fn collage(&mut self, ui: &mut Ui) {
        let places = self.collage_places();
        let about = Tip(
            t("كولاج جديد", "New collage"),
            t(
                "اختر من 2 إلى 9 صور أو مقاطع، فتملأ الإطار معًا",
                "Pick 2 to 9 pictures or clips to fill the frame together",
            ),
            "",
        );
        let (width, name) = (ui.available_width(), t("اختر صور الكولاج", "Pick pictures for a collage"));
        if button(ui, Some(icons::TEMPLATES), name, false, width, about).clicked() {
            self.new_collage();
        }
        if places.len() < 2 {
            return hint(
                ui,
                t("أو حدد صورًا على الخط الزمني: Ctrl مع النقر", "Or select pictures on the timeline: Ctrl and click"),
            );
        }
        let (w, h) = (self.project.width as f32, self.project.height as f32);
        let layouts = collage::layouts(places.len());
        let now: Vec<Cell> = places.iter().map(|p| p.2).collect();
        let known = collage::known(&now, (w, h));
        let order = known.as_ref().map_or_else(|| (0..places.len()).collect(), |k| k.1.clone());
        let ids: Vec<u64> = order.into_iter().map(|i| places[i].0).collect();
        let known_now = known.is_some();
        let mut layout = known.map(|k| k.0);
        let mut again = false;
        if known_now && !ui.input(|i| i.pointer.any_down()) {
            // What the pictures have, such as after the project is opened again.
            let side = w.min(h) / 100.0;
            let round = ids.iter().filter_map(|id| {
                let l = self.project.layer(*id)?;
                Some(l.mask?.radius * l.scale.at(self.time.clamp(l.start, l.end)))
            });
            self.library.collage.round = (round.fold(0.0, f32::max) / side).clamp(0.0, 50.0);
            self.library.collage.gap = (now.iter().map(|c| c[0]).fold(w, f32::min) / side).clamp(0.0, 10.0);
        }
        let (mut gap, mut round) = (self.library.collage.gap, self.library.collage.round);
        grid(ui, layouts.len(), 58.0, 48.0, |ui, i, rect, response| {
            let on = layout == Some(i);
            let edge = if on { ACCENT } else { LINE };
            ui.painter().rect_filled(rect, 6, if response.hovered() { HOVER } else { BACK });
            ui.painter().rect_stroke(rect, 6, Stroke::new(1.0, edge), StrokeKind::Inside);
            let inner = rect.shrink(6.0);
            for c in &layouts[i] {
                let [x, y, w, h] = collage::place(*c, (inner.width(), inner.height()), 2.0);
                let cell = Rect::from_min_size(inner.min + vec2(x, y), vec2(w, h));
                ui.painter().rect_filled(cell, 1, if on { ACCENT } else { WEAK });
            }
            if response.clicked() {
                layout = Some(i);
                again = true;
            }
        });
        again |= number(ui, t("المسافة", "Gap"), &mut gap, 0.0..=10.0, 1.5, "%");
        again |= number(ui, t("استدارة الزوايا", "Corners"), &mut round, 0.0..=50.0, 0.0, "%");
        (self.library.collage.gap, self.library.collage.round) = (gap, round);
        if again {
            self.lay_out(&ids, layout.unwrap_or(0));
        }
        hint(ui, t("اسحب صورة فوق أخرى لتبادلا مكانيهما", "Drag a picture onto another to trade places"));
        self.collage_map(ui, &places, (w, h));
    }

    fn lay_out(&mut self, ids: &[u64], layout: usize) {
        let s = &self.library.collage;
        let (gap, round) = (s.gap / 100.0, s.round / 100.0);
        match collage::arrange(&self.project, self.store.dir(), ids, layout, gap, round) {
            Ok(commands) => _ = self.change_all(commands),
            Err(e) => self.fail(e),
        }
    }

    /// The selected pictures with the size of their files and where they are now.
    fn collage_places(&mut self) -> Vec<(u64, Facts, Cell)> {
        let mut out = Vec::new();
        for id in self.collage_ids() {
            let Some(l) = self.project.layer(id) else { continue };
            let Some(path) = collage::file(l).map(|f| self.store.dir().join(f)) else { continue };
            let Some(f) = self.thumbs.facts(&path).filter(|f| f.width > 0) else { continue };
            out.push((id, f, collage::now(l, f, self.time.clamp(l.start, l.end))));
        }
        out
    }

    /// The canvas in small, with the pictures where they are.
    fn collage_map(&mut self, ui: &mut Ui, all: &[(u64, Facts, Cell)], (w, h): (f32, f32)) {
        let wide = ui.available_width();
        let k = (wide / w).min(190.0 / h);
        let (line, _) = ui.allocate_exact_size(vec2(wide, h * k), Sense::hover());
        let map = Rect::from_center_size(line.center(), vec2(w, h) * k);
        ui.painter().rect_filled(map, 4, BACK);
        let mut places: Vec<(u64, Facts, Cell, Rect)> = Vec::new();
        for (id, f, cell) in all {
            let [x, y, cw, ch] = *cell;
            let rect = Rect::from_min_size(map.min + vec2(x, y) * k, vec2(cw, ch) * k);
            places.push((*id, *f, *cell, rect));
            let Some(l) = self.project.layer(*id) else { continue };
            let Some(path) = collage::file(l).map(|f| self.store.dir().join(f)) else { continue };
            if let Some(picture) = self.thumbs.file(&path, f.seconds, 1, 8) {
                let c = l.crop;
                let uv = Rect::from_min_max(pos2(c.left, c.top), pos2(1.0 - c.right, 1.0 - c.bottom));
                ui.painter().with_clip_rect(map).image(picture.id(), rect, uv, Color32::WHITE);
            }
        }
        let pointer = ui.input(|i| i.pointer.interact_pos());
        let under = |not: u64| places.iter().rev().find(|p| p.0 != not && pointer.is_some_and(|q| p.3.contains(q)));
        let mut trade = None;
        for (id, .., rect) in &places {
            let response = ui.interact(rect.intersect(map), ui.scope_id().with(("collage", id)), Sense::drag());
            if response.drag_started() {
                self.library.collage.held = Some(*id);
            }
            if response.hovered() || response.dragged() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
            }
            if response.drag_stopped() {
                trade = self.library.collage.held.take().and_then(|held| Some((held, under(held)?.0)));
            }
        }
        if let Some(held) = self.library.collage.held {
            for (id, .., rect) in &places {
                let to = under(held).is_some_and(|p| p.0 == *id);
                if *id == held || to {
                    ui.painter().rect_filled(*rect, 0, ACCENT.gamma_multiply(if to { 0.45 } else { 0.2 }));
                    ui.painter().rect_stroke(*rect, 0, Stroke::new(2.0, ACCENT), StrokeKind::Inside);
                }
            }
        }
        let Some((a, b)) = trade else { return };
        let of = |id: u64| places.iter().find(|p| p.0 == id).and_then(|p| Some((self.project.layer(id)?, p.1, p.2)));
        if let (Some((a, fa, ca)), Some((b, fb, cb))) = (of(a), of(b)) {
            // Each takes the other's corners too.
            let round = |l: &Layer| l.mask.map_or(0.0, |m| m.radius * l.scale.at(self.time.clamp(l.start, l.end)));
            let commands = [collage::fill(a, fa, cb, round(b)), collage::fill(b, fb, ca, round(a))].concat();
            self.change_all(commands);
        }
    }

    fn new_collage(&mut self) {
        let kinds: Vec<&str> = media::IMAGES.iter().chain(&media::VIDEOS).copied().collect();
        let picked = rfd::FileDialog::new().add_filter(t("صور ومقاطع", "Pictures and clips"), &kinds).pick_files();
        if let Some(files) = picked {
            self.make_collage(files);
        }
    }

    fn make_collage(&mut self, files: Vec<PathBuf>) {
        if !(2..=collage::MOST).contains(&files.len()) {
            return self.note(t("اختر من 2 إلى 9 صور", "Pick 2 to 9 pictures"));
        }
        let paths = self.import(files);
        self.flush();
        let (gap, round) = (self.library.collage.gap / 100.0, self.library.collage.round / 100.0);
        let made = collage::add(&self.project, self.store.dir(), &paths, self.slot(), gap, round);
        match made {
            Ok(commands) => {
                let last = self.change_all(commands);
                self.flush();
                if let Some(id) = last.or_else(|| self.project.layers.last().map(|l| l.id)) {
                    self.select(id, false, false);
                }
            }
            Err(e) => self.fail(e),
        }
    }
}
