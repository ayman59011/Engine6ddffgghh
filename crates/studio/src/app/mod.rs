//! The window. It changes the project only through commands, like the MCP server does.
mod panels;
mod player;
mod timeline;
mod worker;

use crate::{current, report};
use eframe::egui;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Instant, SystemTime};
use studio_core::*;

pub fn run(path: Option<PathBuf>) -> Result<(), String> {
    let store = match path {
        Some(p) => Store::open(p)?,
        None => current::open()?,
    };
    current::set(&store)?;
    // OpenGL is light and works on most PCs. Where it does not, wgpu can use
    // DirectX or Vulkan, down to Windows' software renderer.
    let mut failures = Vec::new();
    for renderer in [eframe::Renderer::Glow, eframe::Renderer::Wgpu] {
        match std::panic::catch_unwind(|| open_window(store.clone(), renderer)) {
            Ok(Ok(())) => return Ok(()),
            Ok(Err(e)) => failures.push(format!("{renderer:?}: {e}")),
            Err(_) => failures.push(format!("{renderer:?}: crashed")),
        }
        if let Some(last) = failures.last() {
            report::log(last);
        }
    }
    Err(failures.join("\n"))
}

fn open_window(store: Store, renderer: eframe::Renderer) -> Result<(), String> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([1360.0, 860.0]).with_min_inner_size([800.0, 500.0]),
        renderer,
        ..Default::default()
    };
    eframe::run_native("Motion Studio", options, Box::new(|cc| Ok(Box::new(App::new(cc, store)?))))
        .map_err(|e| e.to_string())
}

#[derive(Default)]
struct Export {
    progress: f32,
    cancel: bool,
    done: Option<Result<PathBuf, String>>,
}

pub struct App {
    store: Store,
    /// What the window shows: the saved project plus any change still being dragged.
    project: Project,
    modified: Option<SystemTime>,
    /// Commands of the drag in progress, saved as one undo step when it ends.
    draft: Vec<(String, Command)>,
    selected: Option<u64>,
    time: f32,
    playing: bool,
    last_tick: Instant,
    worker: worker::Worker,
    message: String,
    export: Option<Arc<Mutex<Export>>>,
    show_connect: bool,
    checked: Instant,
    /// Sound of the playback in progress.
    sound: Option<Sound>,
    waves: HashMap<PathBuf, Wave>,
    /// Start, end and pointer position when a timeline drag began.
    drag_from: Option<(f32, f32, f32)>,
}

struct Sound {
    /// What was mixed, to mix again after an edit.
    of: Project,
    player: Option<player::Player>,
}

/// Loudness of a file, filled in by a background thread.
type Wave = Arc<Mutex<Option<Vec<f32>>>>;

/// Commands with the same key replace each other while dragging.
fn key(c: &Command) -> String {
    let kind = std::mem::discriminant(c);
    match c {
        Command::Set { id, prop, .. } | Command::Keyframe { id, prop, .. } => format!("{kind:?}{id}{prop:?}"),
        Command::UpdateLayer { id, .. }
        | Command::SetEffects { id, .. }
        | Command::SetClip { id, .. }
        | Command::SetStyle { id, .. }
        | Command::SetMask { id, .. }
        | Command::SetTransitions { id, .. } => {
            format!("{kind:?}{id}")
        }
        _ => format!("{kind:?}"),
    }
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>, store: Store) -> Result<Self, String> {
        // Lets the interface show Arabic letters typed into fields.
        let mut fonts = egui::FontDefinitions::default();
        fonts.font_data.insert(
            "cairo".into(),
            Arc::new(egui::FontData::from_static(include_bytes!("../../../../assets/Cairo.ttf"))),
        );
        for family in fonts.families.values_mut() {
            family.push("cairo".into());
        }
        cc.egui_ctx.set_fonts(fonts);
        let project = store.load()?;
        Ok(Self {
            modified: modified(&store),
            project,
            selected: None,
            draft: Vec::new(),
            time: 0.0,
            playing: false,
            last_tick: Instant::now(),
            worker: worker::Worker::new(cc.egui_ctx.clone()),
            message: String::new(),
            export: None,
            show_connect: false,
            checked: Instant::now(),
            sound: None,
            waves: HashMap::new(),
            drag_from: None,
            store,
        })
    }

    fn open(&mut self, path: PathBuf) {
        self.flush();
        match Store::open(path).and_then(|s| current::set(&s).map(|_| s)) {
            Ok(s) => {
                self.store = s;
                self.draft.clear();
                self.selected = None;
                self.time = 0.0;
                self.sound = None;
                self.reload();
            }
            Err(e) => self.message = e,
        }
    }

    fn reload(&mut self) {
        self.modified = modified(&self.store);
        match self.store.load() {
            Ok(p) => self.project = p,
            Err(e) => self.message = e,
        }
    }

    /// Shows the change at once; `flush` saves it when the pointer is released.
    fn change(&mut self, command: Command) {
        let mut preview = self.project.clone();
        match apply(&mut preview, command.clone()) {
            Ok(created) => {
                self.project = preview;
                self.selected = created.or(self.selected);
                let k = key(&command);
                // Additions and the like must never replace each other.
                let repeatable = matches!(
                    command,
                    Command::Set { .. }
                        | Command::Keyframe { .. }
                        | Command::UpdateLayer { .. }
                        | Command::SetEffects { .. }
                        | Command::SetClip { .. }
                        | Command::SetCanvas { .. }
                        | Command::SetStyle { .. }
                        | Command::SetMask { .. }
                        | Command::SetTransitions { .. }
                );
                match self.draft.iter_mut().find(|(old, _)| repeatable && *old == k) {
                    Some(slot) => slot.1 = command,
                    None => self.draft.push((k, command)),
                }
                self.message.clear();
            }
            Err(e) => self.message = e,
        }
    }

    fn flush(&mut self) {
        if self.draft.is_empty() {
            return;
        }
        let commands = self.draft.drain(..).map(|(_, c)| c).collect();
        if let Err(e) = self.store.edit(commands) {
            self.message = e;
        }
        self.reload();
    }

    fn travel(&mut self, forward: bool) {
        self.flush();
        let result = if forward { self.store.redo() } else { self.store.undo() };
        if let Err(e) = result {
            self.message = e;
        }
        self.reload();
    }

    /// Advances the playhead, following the sound when there is some.
    fn play(&mut self, seconds: f32) {
        if !self.playing {
            self.sound = None;
            return;
        }
        if self.sound.as_ref().is_none_or(|s| s.of != self.project) {
            self.sound = None;
            let player = player::Player::start(&self.project, self.store.dir(), self.time).unwrap_or_else(|e| {
                self.message = e;
                None
            });
            self.sound = Some(Sound { of: self.project.clone(), player });
        }
        match self.sound.as_ref().and_then(|s| s.player.as_ref()) {
            Some(player) => self.time = player.time(),
            None => self.time += seconds,
        }
        if self.time >= self.project.duration {
            self.time = 0.0;
            self.sound = None;
        }
    }

    fn wave(&mut self, path: &str, ctx: &egui::Context) -> Wave {
        let file = self.store.dir().join(path);
        self.waves
            .entry(file.clone())
            .or_insert_with(|| {
                let wave = Wave::default();
                let (out, ctx) = (wave.clone(), ctx.clone());
                std::thread::spawn(move || {
                    let peaks = studio_render::audio::waveform(&file).unwrap_or_default();
                    *out.lock().unwrap_or_else(|e| e.into_inner()) = Some(peaks);
                    ctx.request_repaint();
                });
                wave
            })
            .clone()
    }

    fn split(&mut self) {
        if let Some(id) = self.selected {
            self.change(Command::Split { id, t: self.time });
        }
    }

    fn export_to(&mut self, out: PathBuf, ctx: egui::Context) {
        let state = Arc::new(Mutex::new(Export::default()));
        self.export = Some(state.clone());
        let (project, base, at) = (self.project.clone(), self.store.dir().to_path_buf(), self.time);
        std::thread::spawn(move || {
            let result = studio_render::export(&project, &base, &out, at, &mut |done| {
                let mut s = state.lock().unwrap_or_else(|e| e.into_inner());
                s.progress = done;
                ctx.request_repaint();
                !s.cancel
            });
            state.lock().unwrap_or_else(|e| e.into_inner()).done = Some(result.map(|_| out));
            ctx.request_repaint();
        });
    }
}

fn modified(store: &Store) -> Option<SystemTime> {
    std::fs::metadata(&store.path).and_then(|m| m.modified()).ok()
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        // Follow edits made through MCP, and a project switched by it.
        if self.draft.is_empty() && self.checked.elapsed().as_millis() >= 300 {
            self.checked = Instant::now();
            if let Ok(s) = current::open() {
                if s.path != self.store.path {
                    self.open(s.path);
                }
            }
            if modified(&self.store) != self.modified {
                self.reload();
            }
        }
        ctx.request_repaint_after(std::time::Duration::from_millis(300));

        let now = Instant::now();
        self.play((now - self.last_tick).as_secs_f32().min(0.25));
        if self.playing {
            ctx.request_repaint();
        }
        self.last_tick = now;
        self.time = self.time.clamp(0.0, self.project.duration);
        if self.selected.is_some_and(|id| self.project.layer(id).is_none()) {
            self.selected = None;
        }

        self.shortcuts(&ctx);
        egui::Panel::top("top").show(ui, |ui| self.toolbar(ui));
        egui::Panel::bottom("timeline").resizable(true).default_size(240.0).show(ui, |ui| self.timeline(ui));
        egui::Panel::left("layers").exact_size(200.0).show(ui, |ui| self.layer_list(ui));
        egui::Panel::right("properties").exact_size(260.0).show(ui, |ui| self.properties(ui));
        egui::CentralPanel::default().show(ui, |ui| self.canvas(ui));
        self.connect_window(&ctx);

        // One undo step per drag, or per visit to a text field.
        if !ctx.input(|i| i.pointer.any_down()) && !ctx.egui_wants_keyboard_input() {
            self.flush();
        }
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.flush();
    }
}
