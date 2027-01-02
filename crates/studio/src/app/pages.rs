//! The strip of pages above the timeline.
use super::lang::{rtl, t};
use super::theme::*;
use super::thumbs::Thumbs;
use super::widgets::*;
use super::{icons, App, Kind};
use eframe::egui::{self, pos2, vec2, Color32, CursorIcon, Id, Rect, Sense, Stroke, StrokeKind, TextureHandle, Ui};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::PathBuf;
use std::time::SystemTime;
use studio_core::{Command, Project};

#[derive(Default)]
pub struct State {
    /// The page that is being dragged to another place.
    drag: Option<u64>,
    /// The open page when it was last scrolled to.
    shown: Option<u64>,
    looks: Looks,
}

/// What each page looks like, as a number that changes with it.
#[derive(Default)]
pub struct Looks {
    of: PathBuf,
    when: Option<SystemTime>,
    all: Vec<(u64, u64)>,
}

/// What a page is called: its own name, or its number.
pub fn name_of(p: &Project, id: u64) -> String {
    let own = if id == p.page { Some(&p.page_name) } else { p.pages.iter().find(|q| q.id == id).map(|q| &q.name) };
    match own.filter(|n| !n.is_empty()) {
        Some(name) => name.clone(),
        None => {
            let number = p.page_ids().iter().position(|i| *i == id).unwrap_or(0) + 1;
            format!("{} {number}", t("صفحة", "Page"))
        }
    }
}

fn size_of(p: &Project, id: u64) -> (f32, f32) {
    let other = p.pages.iter().find(|q| q.id == id);
    other.map_or((p.width as f32, p.height as f32), |q| (q.width as f32, q.height as f32))
}

fn look(p: &Project) -> u64 {
    let mut h = DefaultHasher::new();
    (p.width, p.height, &p.background).hash(&mut h);
    serde_json::to_string(&(p.duration, &p.layers, &p.camera)).unwrap_or_default().hash(&mut h);
    h.finish()
}

impl App {
    /// A small picture of a page as it was last saved.
    pub(super) fn page_picture(&mut self, id: u64) -> Option<&TextureHandle> {
        let looks = &mut self.pages.looks;
        if looks.of != self.store.path || looks.when != self.modified {
            (looks.of, looks.when) = (self.store.path.clone(), self.modified);
            looks.all = self
                .project
                .page_ids()
                .into_iter()
                .filter_map(|id| Some((id, look(&self.project.with_page(id)?))))
                .collect();
        }
        let version = looks.all.iter().find(|l| l.0 == id)?.1;
        let (project, base) = (&self.project, self.store.dir());
        let make = || project.with_page(id).unwrap_or_default().with_whole_paths(base);
        Thumbs::page(&mut self.thumbs, &format!("page:{}:{id}:", self.store.path.display()), version, make)
    }

    pub(super) fn open_page(&mut self, id: u64) {
        if id == self.project.page {
            return;
        }
        // It belongs to the page it was spoken over.
        self.finish_recording();
        self.flush();
        if let Err(e) = self.store.edit(vec![Command::OpenPage { id }]) {
            return self.fail(e);
        }
        self.reload();
        self.leave_page();
    }

    /// What was going on belonged to the page before.
    fn leave_page(&mut self) {
        self.selected.clear();
        self.playing = false;
        self.sound = None;
        self.time = 0.0;
        self.timeline = Default::default();
    }

    /// Adds, copies, removes or moves a page.
    fn change_pages(&mut self, command: Command) {
        self.finish_recording();
        let before = self.project.page;
        self.change(command);
        self.flush();
        if self.project.page != before {
            self.leave_page();
        }
    }

    /// Goes this many pages on or back.
    pub(super) fn turn_page(&mut self, by: i32) {
        let ids = self.project.page_ids();
        let to = (self.project.page_index() as i32 + by).clamp(0, ids.len() as i32 - 1);
        self.open_page(ids[to as usize]);
    }

    fn remove_page(&mut self, id: u64) {
        self.change_pages(Command::RemovePage { id });
        self.toast(Kind::Note, t("حُذفت الصفحة. Ctrl+Z يعيدها", "The page is gone. Ctrl+Z brings it back"), None);
    }

    pub(super) fn page_strip(&mut self, ui: &mut Ui) {
        let full = ui.max_rect();
        ui.painter().hline(full.x_range(), full.min.y, Stroke::new(1.0, LINE));
        let (near, far) = (74.0, full.width() - 74.0);
        let (tools, cards) = if rtl() {
            let (cards, tools) = full.split_left_right_at_x(full.min.x + far);
            (tools, cards)
        } else {
            full.split_left_right_at_x(full.min.x + near)
        };
        let ids = self.project.page_ids();
        let now = self.project.page;
        ui.scope_builder(egui::UiBuilder::new().max_rect(tools.shrink2(vec2(6.0, 8.0))), |ui| {
            let about = Tip(
                t("صفحة جديدة", "New page"),
                t("تضيف صفحة فارغة بنفس المقاس بعد المفتوحة", "An empty page of this size after the open one"),
                "",
            );
            let width = ui.available_width();
            if button(ui, Some(icons::PLUS), "", true, width, about).clicked() {
                self.change_pages(Command::AddPage { name: None });
            }
            row(ui, 28.0, |ui| {
                let about = Tip(t("تكرار الصفحة", "Copy page"), t("مع كل ما فيها", "With everything on it"), "");
                if icon_sized(ui, icons::DUPLICATE, 28.0, false, about).clicked() {
                    self.change_pages(Command::DuplicatePage { id: now });
                }
                let about = Tip(t("حذف الصفحة", "Delete page"), t("تحذف الصفحة المفتوحة", "Removes the open page"), "");
                let gone = ui
                    .add_enabled_ui(ids.len() > 1, |ui| icon_sized(ui, icons::DELETE, 28.0, false, about))
                    .inner
                    .clicked();
                if gone {
                    self.remove_page(now);
                }
            });
        });

        let tall = 50.0;
        let wide = |p: &Project, id: u64| {
            let (w, h) = size_of(p, id);
            (tall * w / h).clamp(36.0, 100.0)
        };
        let gap = 10.0;
        let total: f32 = ids.iter().map(|id| wide(&self.project, *id) + gap).sum::<f32>() + gap;
        ui.scope_builder(egui::UiBuilder::new().max_rect(cards), |ui| {
            egui::ScrollArea::horizontal().id_salt("pages").auto_shrink(false).stick_to_right(rtl()).show(ui, |ui| {
                let size = vec2(total.max(ui.available_width()), full.height());
                let (space, _) = ui.allocate_exact_size(size, Sense::hover());
                let mut x = gap;
                let mut places = Vec::new();
                for id in &ids {
                    let w = wide(&self.project, *id);
                    let left = if rtl() { space.max.x - x - w } else { space.min.x + x };
                    places.push((*id, Rect::from_min_size(pos2(left, space.min.y + 8.0), vec2(w, tall))));
                    x += w + gap;
                }
                if self.pages.shown != Some(now) {
                    self.pages.shown = Some(now);
                    if let Some((_, rect)) = places.iter().find(|p| p.0 == now) {
                        ui.scroll_to_rect(rect.expand(gap), None);
                    }
                }
                for (i, (id, rect)) in places.iter().enumerate() {
                    self.page_card(ui, *id, *rect, i, ids.len());
                }
                self.drag_page(ui, &places);
            });
        });
    }

    fn page_card(&mut self, ui: &mut Ui, id: u64, rect: Rect, i: usize, count: usize) {
        let response = ui.interact(rect, Id::unique(("page", id)), Sense::click_and_drag());
        let on = id == self.project.page;
        ui.painter().rect_filled(rect, 4, BACK);
        let (w, h) = size_of(&self.project, id);
        let k = (rect.width() / w).min(rect.height() / h);
        let inside = Rect::from_center_size(rect.center(), vec2(w, h) * k);
        if let Some(picture) = self.page_picture(id) {
            let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
            ui.painter().image(picture.id(), inside, uv, Color32::WHITE);
        }
        let edge = if on {
            ACCENT
        } else if response.hovered() {
            WEAK
        } else {
            LINE
        };
        let stroke = Stroke::new(if on { 2.0 } else { 1.0 }, edge);
        ui.painter().rect_stroke(rect.expand(1.0), 4, stroke, StrokeKind::Outside);
        let below = Rect::from_min_size(pos2(rect.min.x - 4.0, rect.max.y + 3.0), vec2(rect.width() + 8.0, 16.0));
        // The number alone fits below a narrow page.
        let name = name_of(&self.project, id);
        let plain = name == format!("{} {}", t("صفحة", "Page"), i + 1);
        let text = if plain { (i + 1).to_string() } else { name };
        write(ui.painter(), below, &text, 11.5, if on { ACCENT } else { WEAK }, Side::Center);
        if response.clicked() {
            self.open_page(id);
        }
        if response.drag_started() {
            self.pages.drag = Some(id);
        }
        let mut chosen = None;
        let (earlier, later) = if rtl() { (icons::FORWARD, icons::BACK) } else { (icons::BACK, icons::FORWARD) };
        response.context_menu(|ui| {
            if menu_item(ui, icons::DUPLICATE, t("كرّر الصفحة", "Copy page"), "", true) {
                chosen = Some(Command::DuplicatePage { id });
            }
            if menu_item(ui, earlier, t("قدّمها", "Move earlier"), "", i > 0) {
                chosen = Some(Command::MovePage { id, index: i - 1 });
            }
            if menu_item(ui, later, t("أخّرها", "Move later"), "", i + 1 < count) {
                chosen = Some(Command::MovePage { id, index: i + 1 });
            }
            if menu_item(ui, icons::DELETE, t("احذف الصفحة", "Delete page"), "", count > 1) {
                chosen = Some(Command::RemovePage { id });
            }
        });
        match chosen {
            Some(Command::RemovePage { id }) => self.remove_page(id),
            Some(c) => self.change_pages(c),
            None => {}
        }
    }

    fn drag_page(&mut self, ui: &Ui, places: &[(u64, Rect)]) {
        let Some(id) = self.pages.drag else { return };
        let Some(pointer) = ui.ctx().pointer_latest_pos() else { return };
        ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
        // How many of the other pages come before it where it is held.
        let before = |r: &Rect| if rtl() { r.center().x > pointer.x } else { r.center().x < pointer.x };
        let index = places.iter().filter(|(other, r)| *other != id && before(r)).count();
        let others: Vec<&Rect> = places.iter().filter(|p| p.0 != id).map(|p| &p.1).collect();
        let (start, end) = (
            |r: &Rect| if rtl() { r.max.x + 5.0 } else { r.min.x - 5.0 },
            |r: &Rect| {
                if rtl() {
                    r.min.x - 5.0
                } else {
                    r.max.x + 5.0
                }
            },
        );
        let x = others.get(index).map(|r| start(r)).or_else(|| others.last().map(|r| end(r)));
        if let (Some(x), Some((_, r))) = (x, places.first()) {
            ui.painter().vline(x, r.y_range(), Stroke::new(3.0, ACCENT));
        }
        if !ui.input(|i| i.pointer.any_down()) {
            self.pages.drag = None;
            if places.iter().position(|p| p.0 == id) != Some(index) {
                self.change_pages(Command::MovePage { id, index });
            }
        }
    }

    /// Pages to switch on and off for an export. Returns those that are on.
    pub(super) fn page_choice(&mut self, ui: &mut Ui) -> Vec<u64> {
        let ids = self.project.page_ids();
        let off = self.dialog.pages_off.clone();
        let mut clicked = None;
        let rows = ids.len().div_ceil(5).min(3) as f32;
        egui::ScrollArea::vertical().id_salt("page choice").max_height(rows * 100.0).show(ui, |ui| {
            grid(ui, ids.len(), 72.0, 90.0, |ui, i, rect, response| {
                let (id, on) = (ids[i], !off.contains(&ids[i]));
                let name = name_of(&self.project, id);
                let picture = self.page_picture(id).cloned();
                card(ui, rect, &response, None, &name, on);
                let area = Rect::from_min_max(rect.min, rect.max - vec2(0.0, 22.0)).shrink(4.0);
                if let Some(p) = picture {
                    let size = p.resolution_vec2();
                    let k = (area.width() / size.x).min(area.height() / size.y);
                    let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
                    let shade = if on { Color32::WHITE } else { Color32::from_gray(90) };
                    ui.painter().image(p.id(), Rect::from_center_size(area.center(), size * k), uv, shade);
                }
                if on {
                    let mark = rect.right_top() + vec2(-11.0, 11.0);
                    ui.painter().circle_filled(mark, 7.5, ACCENT);
                    paint_icon(ui.painter(), mark, icons::CHECK, 10.0, BACK);
                }
                if response.clicked() {
                    clicked = Some(id);
                }
            });
        });
        if let Some(id) = clicked {
            let off = &mut self.dialog.pages_off;
            match off.iter().position(|o| *o == id) {
                Some(i) => _ = off.remove(i),
                None => off.push(id),
            }
        }
        ids.into_iter().filter(|id| !self.dialog.pages_off.contains(id)).collect()
    }
}
