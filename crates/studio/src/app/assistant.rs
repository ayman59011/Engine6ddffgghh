use super::App;
use eframe::egui::{self, Ui};

#[derive(Default)]
pub struct State {}

impl App {
    pub(super) fn assistant(&mut self, _ui: &mut Ui) {}
    pub(super) fn follow_assistant(&mut self, _ctx: &egui::Context) {}
    pub(super) fn link_page(&mut self, _ui: &mut Ui) {}
}
