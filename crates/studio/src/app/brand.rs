//! The user's brand: its colours, fonts and logo, kept for every project.
use super::lang::t;
use super::theme::*;
use super::widgets::*;
use super::{icons, App, Kind};
use crate::{current, facts};
use eframe::egui::{self, vec2, Color32, Sense, Stroke, StrokeKind, Ui};
use std::path::{Path, PathBuf};
use studio_core::*;
use studio_render::media;

impl App {
    /// Tells every swatch the colours.
    pub(super) fn show_brand(&self, ctx: &egui::Context) {
        let own = self.settings.brand.colors.iter().filter_map(|c| parse_color(c));
        let own: Vec<Color32> = own.map(|[r, g, b, _]| Color32::from_rgb(r, g, b)).collect();
        ctx.data_mut(|d| d.insert_temp(brand_colors(), own));
    }

    fn logo(&self) -> Option<PathBuf> {
        let file = Path::new(&self.settings.logo).file_name()?;
        Some(current::home().join(file)).filter(|f| f.is_file())
    }

    pub(super) fn brand_part(&mut self, ui: &mut Ui) {
        let mut add_logo = false;
        let mut put = false;
        let before = (self.settings.brand.clone(), self.settings.logo.clone());
        section(ui, t("هوية العلامة", "Brand"), false, |ui| {
            hint(ui, t("ألوانك وخطوطك وشعارك، لكل مشاريعك", "Your colours, fonts and logo, for all your projects"));
            self.brand_colors(ui);
            let mut brand = self.settings.brand.clone();
            let keep = (String::new(), t("كما هو في التصميم", "As in the design").to_string());
            for (name, font) in [
                (t("خط العناوين", "Title font"), &mut brand.title_font),
                (t("خط النص", "Text font"), &mut brand.text_font),
            ] {
                let mut all = vec![keep.clone()];
                all.extend(self.font_names(font));
                choose(ui, name, font, &all);
            }
            self.settings.brand = brand;
            add_logo = self.brand_logo(ui);
            let about = Tip(
                t("طبّق الهوية", "Apply the brand"),
                t(
                    "يبدّل ألوان كل الصفحات وخطوطها. يمكنك التراجع بنقرة",
                    "Changes the colours and fonts of every page. One undo takes it back",
                ),
                "",
            );
            let something = self.settings.brand != Brand::default() && self.project.all_layers().next().is_some();
            let width = ui.available_width();
            ui.add_enabled_ui(something, |ui| {
                put = button(ui, Some(icons::BRUSH), about.0, true, width, about).clicked();
            });
        });
        if before != (self.settings.brand.clone(), self.settings.logo.clone()) {
            self.settings.save();
        }
        if put {
            let before = self.project.clone();
            self.change(Command::ApplyBrand { brand: self.settings.brand.clone() });
            if self.project == before {
                self.note(t("لا شيء هنا يتغير بهذه الهوية", "Nothing here changes with this brand"));
            }
        }
        if add_logo {
            self.add_logo();
        }
    }

    fn brand_colors(&mut self, ui: &mut Ui) {
        let colors = &mut self.settings.brand.colors;
        let mut gone = None;
        for (i, c) in colors.iter_mut().enumerate() {
            row(ui, 26.0, |ui| {
                let [r, g, b, _] = parse_color(c).unwrap_or([255; 4]);
                let mut shade = Color32::from_rgb(r, g, b);
                let opaque = egui::color_picker::Alpha::Opaque;
                if egui::color_picker::color_edit_button_srgba(ui, &mut shade, opaque).changed() {
                    *c = format!("#{:02x}{:02x}{:02x}", shade.r(), shade.g(), shade.b());
                }
                let words = if i == 0 {
                    t("اللون الأساسي", "Main colour")
                } else {
                    t("لون إضافي", "Another colour")
                };
                let wide = ui.available_width() - 34.0;
                let (rect, _) = ui.allocate_exact_size(vec2(wide, 22.0), Sense::hover());
                write(ui.painter(), rect.shrink2(vec2(6.0, 0.0)), words, 13.0, WEAK, Side::Start);
                let about = Tip(t("احذف اللون", "Remove the colour"), "", "");
                if icon_sized(ui, icons::CLOSE, 24.0, false, about).clicked() {
                    gone = Some(i);
                }
            });
        }
        if let Some(i) = gone {
            colors.remove(i);
        }
        if colors.len() < MOST_COLORS {
            let (width, name) = (ui.available_width(), t("أضف لونًا", "Add a colour"));
            let about = Tip(name, t("الأول هو الأكثر ظهورًا في التصميم", "The first covers most of a design"), "");
            if button(ui, Some(icons::PLUS), name, false, width, about).clicked() {
                let usual = ["#ff5a3c", "#1e3a5f", "#ffc93c", "#2a9d8f", "#7b4bb3", "#e9edf2"];
                let next = usual.into_iter().find(|u| !colors.iter().any(|c| c == u)).unwrap_or(usual[0]);
                colors.push(next.into());
            }
        }
    }

    /// Returns whether the logo should go on the canvas.
    fn brand_logo(&mut self, ui: &mut Ui) -> bool {
        let mut add = false;
        if let Some(file) = self.logo() {
            row(ui, 56.0, |ui| {
                let (rect, _) = ui.allocate_exact_size(vec2(84.0, 52.0), Sense::hover());
                ui.painter().rect_filled(rect, 6, BACK);
                if let Some(picture) = self.thumbs.file(&file, 0.0, 0, 1) {
                    let size = picture.resolution_vec2();
                    let k = ((rect.width() - 8.0) / size.x).min((rect.height() - 8.0) / size.y);
                    let inside = egui::Rect::from_center_size(rect.center(), size * k);
                    let whole = egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0));
                    ui.painter().image(picture.id(), inside, whole, Color32::WHITE);
                }
                ui.painter().rect_stroke(rect, 6, Stroke::new(1.0, LINE), StrokeKind::Inside);
                let name = t("أضف الشعار", "Add the logo");
                let about = Tip(name, t("يضعه في زاوية التصميم", "Puts it in the corner of the design"), "");
                add = button(ui, Some(icons::PLUS), name, false, 0.0, about).clicked();
            });
        }
        let name = if self.logo().is_some() {
            t("غيّر الشعار", "Change the logo")
        } else {
            t("اختر شعارك", "Pick your logo")
        };
        let about = Tip(name, t("صورة PNG بخلفية شفافة هي الأفضل", "A PNG without a background is best"), "");
        let width = ui.available_width();
        if button(ui, Some(icons::IMAGE), name, false, width, about).clicked() {
            let picked = rfd::FileDialog::new().add_filter(t("صور", "Pictures"), &media::IMAGES).pick_file();
            if let Some(file) = picked {
                self.keep_logo(&file);
            }
        }
        add
    }

    fn keep_logo(&mut self, file: &Path) {
        let kind = facts::extension(file);
        if !media::IMAGES.contains(&kind.as_str()) || facts::read(file).is_err() {
            return self.fail("this picture cannot be read");
        }
        // Under a new name, as the one before may be in use and its small picture is remembered.
        let to = current::free("brand logo", |n| current::home().join(format!("{n}.{kind}")));
        let _ = std::fs::create_dir_all(current::home());
        if let Err(e) = std::fs::copy(file, &to) {
            return self.fail(e.to_string());
        }
        if let Some(old) = self.logo() {
            let _ = std::fs::remove_file(old);
        }
        self.settings.logo = to.file_name().unwrap_or_default().to_string_lossy().into_owned();
    }

    /// A copy in the project's folder, so that a later change of the logo leaves this project as it is.
    fn add_logo(&mut self) {
        let Some(file) = self.logo() else { return };
        let folder = self.store.dir().join("edited");
        let kind = facts::extension(&file);
        let same = |to: &Path| std::fs::read(to).ok().is_some_and(|d| std::fs::read(&file).is_ok_and(|f| f == d));
        let names = std::iter::once("logo".to_string()).chain((2..100).map(|n| format!("logo {n}")));
        let Some(to) = names.map(|n| folder.join(format!("{n}.{kind}"))).find(|to| !to.exists() || same(to)) else {
            return;
        };
        if !to.exists() {
            if let Err(e) = std::fs::create_dir_all(&folder).and_then(|_| std::fs::copy(&file, &to)) {
                return self.fail(e.to_string());
            }
        }
        let Ok(size) = facts::read(&to) else { return self.fail("this picture cannot be read") };
        let (w, h) = (self.project.width as f32, self.project.height as f32);
        let (own_w, own_h) = (size.width.max(1) as f32, size.height.max(1) as f32);
        let side = w.min(h);
        let scale = (side * 0.3 / own_w).min(side * 0.16 / own_h);
        let (x, y) = (w - side * 0.05 - own_w * scale / 2.0, side * 0.05 + own_h * scale / 2.0);
        let layer = LayerSpec {
            content: Content::Image { path: self.keep(&to) },
            name: Some(t("الشعار", "Logo").into()),
            x: Some(x),
            y: Some(y),
            scale: Some(scale),
            start: Some(0.0),
            end: Some(self.project.duration),
            ..LayerSpec::default()
        };
        if self.change(Command::AddLayer { layer }).is_some() {
            self.flush();
            self.toast(Kind::Good, t("أُضيف الشعار", "The logo was added"), None);
        }
    }
}
