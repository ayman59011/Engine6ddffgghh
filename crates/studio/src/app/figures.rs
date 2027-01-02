//! Charts, tables and QR codes: adding them, their looks, and the window for their numbers.
use super::inspector::text_field;
use super::lang::{rtl, t};
use super::theme::*;
use super::widgets::*;
use super::{icons, update, App};
use crate::cells::{self, Cells};
use eframe::egui::{self, vec2, Event, Id, Key, ScrollArea, Ui};
use studio_core::*;

/// The open window with the cells of a layer.
pub struct Sheet {
    id: u64,
    cells: Cells,
    /// What the cells have made, to see when something else has changed it.
    made: Content,
}

fn cell_field(row: usize, column: usize) -> Id {
    Id::unique(("cell", row, column))
}

fn kind_name(kind: ChartKind) -> &'static str {
    match kind {
        ChartKind::Columns => t("أعمدة", "Columns"),
        ChartKind::Bars => t("أشرطة", "Bars"),
        ChartKind::Line => t("خط", "Line"),
        ChartKind::Pie => t("دائرة", "Pie"),
        ChartKind::Ring => t("حلقة", "Ring"),
    }
}

/// The ready ones, sized for a canvas, with words of this colour.
fn ready((w, h): (f32, f32), ink: &str) -> Vec<(Content, &'static str)> {
    let side = w.min(h);
    let names = [t("يناير", "Jan"), t("فبراير", "Feb"), t("مارس", "Mar"), t("أبريل", "Apr")];
    let mut all: Vec<(Content, &'static str)> = ChartKind::ALL
        .into_iter()
        .map(|kind| {
            let series = Series { name: t("المبيعات", "Sales").into(), values: vec![40.0, 65.0, 50.0, 90.0] };
            let chart = Chart {
                kind,
                width: (w * 0.7).round(),
                height: (h * 0.6).min(w * 0.55).round(),
                names: names.map(String::from).to_vec(),
                series: vec![series],
                ink: ink.into(),
                size: (side * 0.035).round(),
                right_to_left: rtl(),
                ..Chart::default()
            };
            (Content::Chart(chart), kind_name(kind))
        })
        .collect();
    let rows = [
        [t("المنتج", "Product"), t("السعر", "Price")],
        [t("قهوة", "Coffee"), "15"],
        [t("شاي", "Tea"), "10"],
        [t("عصير", "Juice"), "18"],
    ];
    let dark = ink == "#ffffff";
    let table = Table {
        width: (w * 0.6).round(),
        rows: rows.map(|r| r.map(String::from).to_vec()).to_vec(),
        ink: ink.into(),
        board: if dark { "#1c1e26" } else { "#ffffff" }.into(),
        size: (side * 0.04).round(),
        right_to_left: rtl(),
        ..Table::default()
    };
    all.push((Content::Table(table), t("جدول", "Table")));
    let code = Qr { text: "https://example.com".into(), size: (side * 0.4).round(), ..Qr::default() };
    all.push((Content::Qr(code), t("رمز QR", "QR code")));
    all
}

impl App {
    pub(super) fn figures(&mut self, ui: &mut Ui) {
        let ground = parse_color(&self.project.background).unwrap_or([0, 0, 0, 255]);
        let ink = if contrast(ground, [255; 4]) >= 3.0 { "#ffffff" } else { "#191919" };
        let all = ready((self.project.width as f32, self.project.height as f32), ink);
        let mut add = None;
        grid(ui, all.len(), 78.0, 86.0, |ui, i, rect, response| {
            let key = format!("figure:{i}:{}", rtl());
            let picture = self.thumbs.design(ui.ctx(), &key, 1.0, response.hovered(), || {
                let mut p = Project { width: 320, height: 260, background: "#1c1e26".into(), ..Project::default() };
                let mut content = ready((430.0, 400.0), "#ffffff").swap_remove(i).0;
                match &mut content {
                    Content::Chart(c) => (c.size, c.values) = (26.0, false),
                    Content::Table(c) => (c.size, c.width) = (30.0, 280.0),
                    Content::Qr(c) => c.size = 200.0,
                    _ => {}
                }
                let _ = apply(&mut p, Command::AddLayer { layer: LayerSpec { content, ..LayerSpec::default() } });
                p
            });
            card(ui, rect, &response, picture, all[i].1, false);
            if response.clicked() {
                add = Some(i);
            }
        });
        let Some(i) = add else { return };
        let (start, end) = self.slot();
        let content = all[i].0.clone();
        let code = matches!(content, Content::Qr(_));
        let layer = LayerSpec { content, start: Some(start), end: Some(end), ..LayerSpec::default() };
        self.change(Command::AddLayer { layer });
        self.flush();
        self.inspector.tab = super::inspector::Tab::Basic;
        self.inspector.write = code;
        if let Some(id) = self.project.layers.iter().map(|l| l.id).max().filter(|_| !code) {
            self.open_sheet(id);
        }
    }

    /// Opens the cells of a chart or table. Does nothing for other layers.
    pub(super) fn open_sheet(&mut self, id: u64) {
        let Some(l) = self.project.layer(id) else { return };
        if matches!(l.content, Content::Chart(_) | Content::Table(_)) {
            let whole = (l.start + l.appears() + 0.05).min(l.end - 0.05);
            self.sheet = Some(Sheet { id, cells: cells::of(&l.content), made: l.content.clone() });
            // Where all of it is seen.
            if !(whole..l.end).contains(&self.time) {
                self.playing = false;
                self.seek(whole);
            }
        }
    }

    fn data_button(&mut self, ui: &mut Ui, id: u64) {
        let about = Tip(
            t("البيانات", "Data"),
            t("اكتب الأسماء والأرقام، أو الصقها من Excel", "Type the names and numbers, or paste them from Excel"),
            "",
        );
        let width = ui.available_width();
        if button(ui, Some(icons::PENCIL), t("عدّل البيانات", "Edit the data"), true, width, about).clicked()
        {
            self.open_sheet(id);
        }
    }

    pub(super) fn chart(&mut self, ui: &mut Ui, id: u64, c: &mut Chart) -> bool {
        self.data_button(ui, id);
        let side = self.project.width.max(self.project.height) as f32;
        let kinds = ChartKind::ALL.map(|k| (k, kind_name(k).to_string()));
        let mut changed = choose(ui, t("النوع", "Kind"), &mut c.kind, &kinds);
        if c.kind.is_round() && c.series.len() > 1 {
            hint(ui, t("الدائرة تعرض أول عمود من الأرقام فقط", "A pie shows the first column of numbers only"));
        }
        if c.kind.is_round() && c.names.len() > 8 {
            hint(ui, t("ما بعد السابع يُجمع في «أخرى»", "Parts after the seventh are shown as Other"));
        }
        changed |= number(ui, t("العرض", "Width"), &mut c.width, 40.0..=side * 1.5, side * 0.6, "");
        changed |= number(ui, t("الارتفاع", "Height"), &mut c.height, 40.0..=side * 1.5, side * 0.3, "");
        changed |= self.letters(ui, &mut c.font, &mut c.size, &mut c.ink);
        changed |= switch(ui, t("اكتب الأرقام", "Show the numbers"), &mut c.values);
        label(ui, t("الوحدة بعد الرقم", "Unit after each number"), 13.0, WEAK);
        let options =
            super::edit::Options {
                rows: 1, hint: t("مثل: ر.س أو %", "Such as $ or %"), size: 14.0, send: false
            };
        changed |= self.fields.show(ui, Id::unique(("unit", id)), &mut c.unit, options).changed;
        changed |= common(ui, (&mut c.arabic_digits, &mut c.right_to_left), &mut c.board, &mut c.grow);
        let count = if c.kind.is_round() { c.names.len().min(8) } else { c.series.len() };
        section(ui, t("ألوان الرسم", "Chart colours"), false, |ui| {
            for i in 0..count {
                let name = if c.kind.is_round() { &c.names[i] } else { &c.series[i].name };
                let name: String = if name.is_empty() { (i + 1).to_string() } else { name.chars().take(18).collect() };
                let mut shade = c.color(i);
                if ui.push_id(i, |ui| color(ui, &name, &mut shade)).inner {
                    c.colors = (0..count.max(c.colors.len())).map(|k| c.color(k)).collect();
                    c.colors[i] = shade;
                    changed = true;
                }
            }
        });
        changed
    }

    pub(super) fn table(&mut self, ui: &mut Ui, id: u64, c: &mut Table) -> bool {
        self.data_button(ui, id);
        let side = self.project.width.max(self.project.height) as f32;
        let mut changed = number(ui, t("العرض", "Width"), &mut c.width, 40.0..=side * 1.5, side * 0.6, "");
        changed |= self.letters(ui, &mut c.font, &mut c.size, &mut c.ink);
        changed |= switch(ui, t("الصف الأول عناوين", "First row is a heading"), &mut c.header);
        if c.header {
            changed |= color(ui, t("لون العناوين", "Heading colour"), &mut c.color);
        }
        changed | common(ui, (&mut c.arabic_digits, &mut c.right_to_left), &mut c.board, &mut c.grow)
    }

    pub(super) fn code(&mut self, ui: &mut Ui, id: u64, c: &mut Qr) -> bool {
        label(ui, t("الرابط أو النص داخل الرمز", "Link or words in the code"), 13.0, WEAK);
        let field = text_field(id);
        if self.inspector.wants_to_write(ui) {
            ui.memory_mut(|m| m.request_focus(field));
        }
        let options = super::edit::Options { rows: 2, hint: "https://", size: 14.0, send: false };
        let mut changed = self.fields.show(ui, field, &mut c.text, options).changed;
        if c.text.len() > 1200 {
            c.text.truncate(c.text.floor_char_boundary(1200));
        }
        let side = self.project.width.max(self.project.height) as f32;
        changed |= number(ui, t("الحجم", "Size"), &mut c.size, 40.0..=side, side * 0.25, "");
        changed |= color(ui, t("لون المربعات", "Colour of the squares"), &mut c.color);
        changed |= color(ui, t("لون الخلفية", "Ground colour"), &mut c.back);
        hint(
            ui,
            t(
                "اترك حوله فراغًا ولا تضع فوقه شيئًا، وجرّبه بهاتفك قبل النشر",
                "Put nothing over it, and try it with your phone before you publish",
            ),
        );
        changed
    }

    fn letters(&mut self, ui: &mut Ui, font: &mut String, size: &mut f32, ink: &mut String) -> bool {
        if font.is_empty() {
            *font = "Cairo".into();
        }
        let fonts = self.font_names(font);
        let mut changed = choose(ui, t("الخط", "Font"), font, &fonts);
        let side = self.project.width.min(self.project.height) as f32;
        changed |= number(ui, t("حجم الخط", "Font size"), size, 8.0..=(side * 0.2).clamp(9.0, 400.0), side * 0.035, "");
        changed | color(ui, t("لون الكلام", "Colour of the words"), ink)
    }

    pub(super) fn sheet_page(&mut self, ui: &mut Ui) {
        let Some(mut sheet) = self.sheet.take() else { return };
        let Some(now) = self.project.layer(sheet.id).map(|l| l.content.clone()) else { return };
        if now != sheet.made {
            (sheet.cells, sheet.made) = (cells::of(&now), now.clone());
        }
        let chart = matches!(now, Content::Chart(_));
        let limits = cells::limits(&now);
        let before = sheet.cells.clone();
        hint(
            ui,
            t(
                "انسخ خلاياك من Excel ثم اضغط Ctrl+V هنا. من أول خلية يُستبدل كل شيء",
                "Copy cells in Excel, then press Ctrl+V here. From the first cell, everything is replaced",
            ),
        );
        let (rows, columns) = (sheet.cells.len(), sheet.cells[0].len());
        let focus = (0..rows)
            .flat_map(|r| (0..columns).map(move |c| (r, c)))
            .find(|(r, c)| ui.memory(|m| m.has_focus(cell_field(*r, *c))));
        let mut pasted = None;
        ui.input_mut(|i| {
            i.events.retain(|e| match e {
                Event::Paste(s) if focus.is_none() || s.trim_end().contains(['\t', '\n']) => {
                    pasted = Some(s.clone());
                    false
                }
                _ => true,
            });
        });
        if let Some(words) = pasted.filter(|s| !s.trim().is_empty()) {
            let new = cells::split(&words);
            match focus {
                Some(at) if at != (0, 0) => cells::over(&mut sheet.cells, new, at, limits),
                _ => {
                    let (new, cut) = cells::shape(&now, new);
                    sheet.cells = new;
                    if cut {
                        self.note(t("أخذت ما يتسع له الرسم وتركت الباقي", "Took as much as fits and left the rest"));
                    }
                }
            }
        }
        // Enter goes down, and makes a row after the last.
        let enter = ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Enter));
        if let Some((r, c)) = focus.filter(|_| enter) {
            if r + 1 == sheet.cells.len() && r + 1 < limits.0 {
                sheet.cells.push(vec![String::new(); columns]);
            }
            ui.memory_mut(|m| m.request_focus(cell_field((r + 1).min(sheet.cells.len() - 1), c)));
        }

        let (rows, columns) = (sheet.cells.len(), sheet.cells[0].len());
        let least = if chart { 2 } else { 1 };
        let wide = ((ui.available_width() - 50.0) / columns as f32 - 6.0).max(96.0);
        let (mut less_row, mut less_column) = (None, None);
        ScrollArea::both().max_height(330.0).auto_shrink([false, true]).show(ui, |ui| {
            ui.set_min_width((wide + 6.0) * columns as f32 + 36.0);
            ui.spacing_mut().item_spacing = vec2(6.0, 4.0);
            if columns > least {
                row(ui, 22.0, |ui| {
                    for c in 0..columns {
                        ui.allocate_ui(vec2(wide, 22.0), |ui| {
                            ui.set_width(wide);
                            if c > 0 || !chart {
                                ui.push_id(("column", c), |ui| {
                                    let about = Tip(t("احذف العمود", "Delete the column"), "", "");
                                    if icon_sized(ui, icons::CLOSE, 20.0, false, about).clicked() {
                                        less_column = Some(c);
                                    }
                                });
                            }
                        });
                    }
                });
            }
            for r in 0..rows {
                row(ui, 34.0, |ui| {
                    for c in 0..columns {
                        ui.allocate_ui(vec2(wide, 34.0), |ui| {
                            ui.set_width(wide);
                            if chart && (r, c) == (0, 0) {
                                label(ui, t("الأسماء", "Names"), 13.0, WEAK);
                                return;
                            }
                            let hint = match (chart, r, c) {
                                (true, 0, _) => t("اسم العمود", "Series"),
                                (true, _, 0) => t("الاسم", "Name"),
                                (true, ..) => "0",
                                _ => "",
                            };
                            let cell = &mut sheet.cells[r][c];
                            let options = super::edit::Options { rows: 1, hint, size: 13.5, send: false };
                            self.fields.show(ui, cell_field(r, c), cell, options);
                            if cell.len() > 300 {
                                cell.truncate(cell.floor_char_boundary(300));
                            }
                            let number = chart && r > 0 && c > 0;
                            if number && !cell.trim().is_empty() && cells::read(cell).is_none() {
                                let about = t("هذا ليس رقمًا، فيُحسب صفرًا", "This is not a number and counts as 0");
                                let edge = egui::Stroke::new(1.5, BAD);
                                let rect = ui.min_rect();
                                ui.painter().rect_stroke(rect, RADIUS, edge, egui::StrokeKind::Inside);
                                ui.interact(rect, Id::unique(("bad", r, c)), egui::Sense::hover()).on_hover_text(about);
                            }
                        });
                    }
                    if rows > least && (r > 0 || !chart) {
                        ui.push_id(("row", r), |ui| {
                            let about = Tip(t("احذف الصف", "Delete the row"), "", "");
                            if icon_sized(ui, icons::DELETE, 24.0, false, about).clicked() {
                                less_row = Some(r);
                            }
                        });
                    }
                });
            }
        });
        ui.add_space(8.0);
        row(ui, 34.0, |ui| {
            let about =
                Tip(t("صف جديد", "New row"), t("أو اضغط Enter في آخر صف", "Or press Enter in the last row"), "");
            ui.add_enabled_ui(rows < limits.0, |ui| {
                if button(ui, Some(icons::PLUS), t("صف", "Row"), false, 110.0, about).clicked() {
                    sheet.cells.push(vec![String::new(); columns]);
                }
            });
            let about = Tip(t("عمود جديد", "New column"), "", "");
            ui.add_enabled_ui(columns < limits.1, |ui| {
                if button(ui, Some(icons::PLUS), t("عمود", "Column"), false, 110.0, about).clicked() {
                    sheet.cells.iter_mut().for_each(|r| r.push(String::new()));
                }
            });
        });
        if let Some(r) = less_row {
            sheet.cells.remove(r);
        }
        if let Some(c) = less_column {
            sheet.cells.iter_mut().for_each(|r| drop(r.remove(c)));
        }
        if sheet.cells != before {
            sheet.made = cells::put(&now, &sheet.cells);
            if sheet.made != now {
                let mut command = update(sheet.id);
                if let Command::UpdateLayer { content, .. } = &mut command {
                    *content = Some(sheet.made.clone());
                }
                self.change(command);
            }
        }
        self.sheet = Some(sheet);
    }
}

/// The rows that charts and tables share.
fn common(ui: &mut Ui, (digits, right): (&mut bool, &mut bool), board: &mut String, grow: &mut f32) -> bool {
    let mut changed = switch(ui, t("أرقام عربية ١٢٣", "Arabic digits"), digits);
    changed |= switch(ui, t("من اليمين إلى اليسار", "From right to left"), right);
    let mut has = !board.is_empty();
    if switch(ui, t("خلفية", "Ground"), &mut has) {
        *board = if has { "#1c1e26".into() } else { String::new() };
        changed = true;
    }
    if has {
        changed |= color(ui, t("لون الخلفية", "Ground colour"), board);
    }
    changed | number(ui, t("مدة الظهور", "Takes to appear"), grow, 0.0..=10.0, 1.2, "s")
}
