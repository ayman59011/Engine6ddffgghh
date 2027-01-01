//! Colours and sizes of the interface.
use eframe::egui::{self, Color32, CornerRadius, Stroke};
use std::sync::Arc;

pub const BACK: Color32 = Color32::from_rgb(13, 14, 18);
pub const PANEL: Color32 = Color32::from_rgb(22, 23, 29);
pub const RAISED: Color32 = Color32::from_rgb(32, 34, 42);
pub const HOVER: Color32 = Color32::from_rgb(43, 46, 57);
pub const LINE: Color32 = Color32::from_rgb(42, 44, 54);
pub const TEXT: Color32 = Color32::from_rgb(236, 237, 242);
pub const WEAK: Color32 = Color32::from_rgb(154, 158, 174);
pub const FAINT: Color32 = Color32::from_rgb(98, 102, 118);
pub const ACCENT: Color32 = Color32::from_rgb(255, 106, 77);
pub const ACCENT_SOFT: Color32 = Color32::from_rgb(66, 38, 36);
pub const GOOD: Color32 = Color32::from_rgb(74, 201, 138);
pub const BAD: Color32 = Color32::from_rgb(255, 92, 104);
pub const KEY: Color32 = Color32::from_rgb(255, 210, 90);
pub const RADIUS: u8 = 8;

pub fn icon_font(size: f32) -> egui::FontId {
    egui::FontId::new(size, egui::FontFamily::Name("icons".into()))
}

pub fn install(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    let mut add = |name: &str, data: &'static [u8]| {
        fonts.font_data.insert(name.into(), Arc::new(egui::FontData::from_static(data)));
    };
    add("cairo", include_bytes!("../../../../assets/Cairo.ttf"));
    add("phosphor", include_bytes!("../../../../assets/Phosphor.ttf"));
    for family in fonts.families.values_mut() {
        family.insert(0, "cairo".into());
    }
    fonts.families.insert(egui::FontFamily::Name("icons".into()), vec!["phosphor".into()]);
    ctx.set_fonts(fonts);

    ctx.set_theme(egui::Theme::Dark);
    ctx.all_styles_mut(|s| {
        let v = &mut s.visuals;
        *v = egui::Visuals::dark();
        v.panel_fill = PANEL;
        v.window_fill = PANEL;
        v.window_stroke = Stroke::new(1.0, LINE);
        v.window_corner_radius = CornerRadius::same(12);
        v.menu_corner_radius = CornerRadius::same(RADIUS);
        v.extreme_bg_color = BACK;
        v.faint_bg_color = RAISED;
        v.selection.bg_fill = Color32::from_rgb(140, 62, 48);
        v.selection.stroke = Stroke::new(1.0, TEXT);
        v.hyperlink_color = ACCENT;
        v.override_text_color = None;
        let w = &mut v.widgets;
        for (state, fill, text) in [
            (&mut w.noninteractive, PANEL, TEXT),
            (&mut w.inactive, RAISED, TEXT),
            (&mut w.hovered, HOVER, TEXT),
            (&mut w.active, HOVER, TEXT),
            (&mut w.open, HOVER, TEXT),
        ] {
            state.bg_fill = fill;
            state.weak_bg_fill = fill;
            state.fg_stroke = Stroke::new(1.0, text);
            state.bg_stroke = Stroke::NONE;
            state.corner_radius = CornerRadius::same(6);
            state.expansion = 0.0;
        }
        w.noninteractive.bg_stroke = Stroke::new(1.0, LINE);
        s.spacing.item_spacing = egui::vec2(6.0, 6.0);
        s.spacing.button_padding = egui::vec2(8.0, 4.0);
        s.spacing.scroll = egui::style::ScrollStyle::floating();
        s.spacing.scroll.bar_width = 6.0;
        // Room for the bar, so that it never covers names or catches their clicks.
        s.spacing.scroll.floating_allocated_width = 8.0;
        s.spacing.tooltip_width = 280.0;
        s.interaction.tooltip_delay = 0.35;
        s.interaction.selectable_labels = false;
        s.interaction.show_tooltips_only_when_still = true;
    });
}
