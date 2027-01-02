//! The window. It changes the project only through commands, like the MCP server does.
mod assistant;
mod brand;
mod canvas;
mod catalog;
mod collage;
mod dialogs;
mod edit;
mod figures;
mod hand;
mod icons;
mod inspector;
mod lang;
mod library;
mod narration;
mod pages;
mod player;
mod recorder;
mod shelf;
mod speech;
mod start;
mod theme;
mod thumbs;
mod timeline;
mod topbar;
mod widgets;
mod work;
mod worker;

use crate::{current, facts, files, graphics, pack, report, rhythm};
use eframe::egui;
use lang::t;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime};
use studio_core::*;
use studio_render::{layered, media, sheets};

pub fn run(path: Option<PathBuf>) -> Result<(), String> {
    // A project opened by its file goes straight to the editor.
    let packed = path.clone().filter(|p| facts::extension(p) == pack::KIND);
    let start = path.is_none() || packed.is_some();
    let store = match path {
        Some(p) if packed.is_none() => Store::open(p)?,
        _ => current::open()?,
    };
    current::set(&store)?;
    // OpenGL is light and works on most PCs. Where it does not, wgpu can use
    // DirectX or Vulkan, down to Windows' software renderer.
    let mut failures = Vec::new();
    for renderer in [eframe::Renderer::Glow, eframe::Renderer::Wgpu] {
        match std::panic::catch_unwind(|| open_window(store.clone(), renderer, start, packed.clone())) {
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

fn open_window(store: Store, renderer: eframe::Renderer, start: bool, packed: Option<PathBuf>) -> Result<(), String> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1360.0, 820.0])
            .with_min_inner_size([960.0, 600.0])
            .with_maximized(true)
            .with_icon(icon()),
        renderer,
        ..Default::default()
    };
    let make = |cc: &eframe::CreationContext<'_>| {
        let mut app = App::new(cc, store, start)?;
        if let Some(file) = packed {
            app.unpack(file, cc.egui_ctx.clone());
        }
        Ok(Box::new(app) as Box<dyn eframe::App>)
    };
    eframe::run_native("Motion Studio", options, Box::new(make)).map_err(|e| e.to_string())
}

/// The app's mark: a play sign with a keyframe's corner.
fn icon() -> egui::IconData {
    const MARK: [(f32, f32); 3] = [(22.0, 17.0), (22.0, 47.0), (49.0, 32.0)];
    let mut p = Project { width: 64, height: 64, background: "#00000000".into(), ..Project::default() };
    let rect = Content::Rect { width: 60.0, height: 60.0, color: "#ff6a4d".into(), radius: 16.0 };
    let points = [MARK[0], MARK[1], MARK[2], MARK[0]].map(|(x, y)| [x, y]).to_vec();
    let edge = studio_core::Stroke { color: "#1c0d0a".into(), width: 6.0, points };
    let fill = (0..9).map(|i| studio_core::Stroke {
        color: "#1c0d0a".into(),
        width: 6.0,
        points: vec![[22.0 + i as f32 * 2.5, 18.0 + i as f32 * 1.4], [22.0 + i as f32 * 2.5, 46.0 - i as f32 * 1.4]],
    });
    let strokes = fill.chain([edge]).collect();
    for content in [rect, Content::Drawing { width: 64.0, height: 64.0, strokes }] {
        let _ = apply(&mut p, Command::AddLayer { layer: LayerSpec { content, ..LayerSpec::default() } });
    }
    let rgba = studio_render::Renderer::new(".").frame(&p, 0.0, 1.0).map(|f| f.take()).unwrap_or_default();
    egui::IconData { rgba, width: 64, height: 64 }
}

/// What is being written in the background.
#[derive(Clone, Copy, PartialEq)]
enum Job {
    Export,
    Pack,
    Unpack,
}

struct Export {
    job: Job,
    progress: f32,
    cancel: bool,
    /// The last file, and how many were made.
    done: Option<Result<(PathBuf, usize), String>>,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Section {
    Media,
    Text,
    Shapes,
    Audio,
    Transitions,
    Effects,
    Templates,
    Assistant,
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Good,
    Bad,
    Note,
}

struct Toast {
    text: String,
    kind: Kind,
    since: Instant,
    /// A file to show in its folder.
    file: Option<PathBuf>,
}

/// Whether ffmpeg is there, or being installed.
#[derive(Clone, Copy, PartialEq)]
enum Tools {
    /// Just now, so that pictures which failed before are made again.
    Installed,
    Checking,
    Ready,
    Missing,
    Installing,
}

/// Freehand drawing on the canvas.
struct Brush {
    on: bool,
    color: String,
    width: f32,
    /// The line being drawn, in canvas pixels.
    points: Vec<[f32; 2]>,
}

pub struct App {
    store: Store,
    settings: current::Settings,
    /// What the window shows: the saved project plus any change still being dragged.
    project: Project,
    modified: Option<SystemTime>,
    /// Commands of the drag in progress, saved as one undo step when it ends.
    draft: Vec<(String, Command)>,
    /// Selected layers; the last one is shown in the inspector.
    selected: Vec<u64>,
    time: f32,
    playing: bool,
    last_tick: Instant,
    worker: worker::Worker,
    thumbs: thumbs::Thumbs,
    fields: edit::Fields,
    toasts: Vec<Toast>,
    export: Option<Arc<Mutex<Export>>>,
    checked: Instant,
    /// Sound of the playback in progress.
    sound: Option<Sound>,
    waves: HashMap<PathBuf, Wave>,
    beats: HashMap<PathBuf, Beats>,
    section: Section,
    library: library::State,
    inspector: inspector::State,
    timeline: timeline::State,
    canvas: canvas::State,
    dialog: dialogs::State,
    pages: pages::State,
    /// The welcome page is showing.
    start: bool,
    brush: Brush,
    hand: hand::State,
    recorder: Option<recorder::Recorder>,
    tools: Arc<Mutex<Tools>>,
    assistant: assistant::State,
    speech: speech::State,
    narration: narration::State,
    /// A PDF to add, how many pages it has, and the first and last that are wanted.
    sheet: Option<figures::Sheet>,
    /// A Photoshop file that waits for how to open it.
    psd: Option<(PathBuf, crate::layers::Wish)>,
    sheets: Option<(PathBuf, usize, usize, usize)>,
    /// A newer version of the app, once it is known.
    news: Arc<Mutex<Option<crate::news::News>>>,
    /// What the graphics card was measured to be good for, and whether that is being measured.
    speed: Arc<Mutex<(Option<studio_render::speed::Speed>, bool)>>,
    /// The user knows that the card failed.
    card_lost: bool,
    work: Option<work::Job>,
    /// How much shake to take out.
    smooth: u32,
    larger: studio_render::enlarge::Way,
    /// The speed of enlarging on this computer and the frame rate, for each video that was asked about.
    timing: HashMap<PathBuf, Timing>,
    /// Fonts to choose from besides the built-in ones: added by the user, then installed on the computer.
    fonts: Arc<Mutex<(Vec<String>, Vec<String>)>>,
}

struct Sound {
    /// What was mixed, to mix again after an edit.
    of: Project,
    player: Option<player::Player>,
}

/// Loudness of a file, filled in by a background thread.
type Wave = Arc<Mutex<Option<Vec<f32>>>>;

/// Beats of a file, filled in by a background thread.
type Beats = Arc<Mutex<Option<Result<Vec<f32>, String>>>>;

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Two measured numbers, once they are there; None in it if they could not be had.
type Timing = Arc<OnceLock<Option<(f32, f32)>>>;

/// Changes that come many times during a drag. The last one with the same key replaces the others.
fn repeats(c: &Command) -> Option<String> {
    let kind = std::mem::discriminant(c);
    match c {
        Command::Set { id, prop, .. } => Some(format!("{kind:?}{id}{prop:?}")),
        Command::Keyframe { id, prop, t, .. } => Some(format!("{kind:?}{id}{prop:?}{t}")),
        Command::SetKeyframes { id, prop, .. } => Some(format!("{kind:?}{id}{prop:?}")),
        Command::UpdateLayer { id, .. }
        | Command::SetEffects { id, .. }
        | Command::SetClip { id, .. }
        | Command::SetStyle { id, .. }
        | Command::SetTextStyle { id, .. }
        | Command::SetGradient { id, .. }
        | Command::SetTextPath { id, path: Some(_) }
        | Command::SetMorphs { id, .. }
        | Command::SetReact { id, react: Some(_) }
        | Command::SetMotion { id, .. }
        | Command::SetPace { id, .. }
        | Command::SetSound { id, .. }
        | Command::SetTone { id, .. }
        | Command::SetMask { id, .. }
        | Command::SetOutline { id, .. }
        | Command::SetErased { id, .. }
        | Command::SetCutout { id, cutout: Some(_) }
        | Command::SetSkin { id, skin: Some(_) }
        | Command::SetTransitions { id, .. } => Some(format!("{kind:?}{id}")),
        Command::SetCanvas { .. } | Command::SetCamera { .. } => Some(format!("{kind:?}")),
        Command::RenamePage { id, .. } => Some(format!("{kind:?}{id}")),
        Command::CameraKeyframe { prop, t, .. } => Some(format!("{kind:?}{prop:?}{t}")),
        _ => None,
    }
}

/// For a layer that goes along with something: gives a property this value at `t` by moving its whole path.
fn shift_path(l: &Layer, prop: Prop, t: f32, value: f32) -> Option<Command> {
    let track = l.track(prop);
    if l.follows == 0 || track.keys.len() < 2 || !matches!(prop, Prop::X | Prop::Y | Prop::Scale) {
        return None;
    }
    let now = track.at(t);
    let change = |v: f32| if prop == Prop::Scale { v * value / now.max(1e-4) } else { v + value - now };
    let keys = track.keys.iter().map(|k| studio_core::Key { v: change(k.v), ..*k }).collect();
    Some(Command::SetKeyframes { id: l.id, prop, keys })
}

/// An update that changes nothing yet.
fn update(id: u64) -> Command {
    Command::UpdateLayer { id, name: None, content: None, start: None, end: None, visible: None, blend: None }
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>, store: Store, start: bool) -> Result<Self, String> {
        theme::install(&cc.egui_ctx);
        let settings = current::Settings::load();
        lang::set_english(settings.english);
        let project = store.load()?;
        let mut app = Self {
            modified: modified(&store),
            project,
            settings,
            selected: Vec::new(),
            draft: Vec::new(),
            time: 0.0,
            playing: false,
            last_tick: Instant::now(),
            worker: worker::Worker::new(cc.egui_ctx.clone()),
            thumbs: thumbs::Thumbs::new(&cc.egui_ctx),
            fields: edit::Fields::new(),
            toasts: Vec::new(),
            export: None,
            checked: Instant::now(),
            sound: None,
            waves: HashMap::new(),
            beats: HashMap::new(),
            section: Section::Media,
            library: library::State::default(),
            inspector: inspector::State::default(),
            timeline: timeline::State::default(),
            canvas: canvas::State::default(),
            dialog: dialogs::State::default(),
            pages: pages::State::default(),
            start,
            brush: Brush { on: false, color: "#ff6a4d".into(), width: 14.0, points: Vec::new() },
            hand: hand::State::default(),
            recorder: None,
            tools: Arc::new(Mutex::new(Tools::Checking)),
            assistant: assistant::State::default(),
            speech: speech::State::default(),
            narration: narration::State::default(),
            sheet: None,
            psd: None,
            sheets: None,
            news: Arc::default(),
            speed: Arc::new(Mutex::new((graphics::known(), false))),
            card_lost: false,
            work: None,
            smooth: studio_render::steady::USUAL,
            larger: studio_render::enlarge::Way { by: 2, clean: false },
            timing: HashMap::new(),
            fonts: Arc::default(),
            store,
        };
        app.dialog.suit(app.project.design);
        app.check_tools(&cc.egui_ctx);
        graphics::follow(&app.settings);
        if app.settings.graphics.is_empty() && graphics::known().is_none() {
            // Later, when the program has settled.
            app.measure_speed(Duration::from_secs(20), &cc.egui_ctx);
        }
        if !app.settings.no_news {
            app.look_for_news(&cc.egui_ctx);
        }
        std::thread::spawn(crate::connect::refresh);
        let fonts = app.fonts.clone();
        std::thread::spawn(move || {
            lock(&fonts).0 = studio_render::fonts::added();
            let installed = studio_render::fonts::installed();
            lock(&fonts).1 = installed;
        });
        Ok(app)
    }

    /// Looks for ffmpeg, which can take a moment, without holding the window up.
    fn check_tools(&self, ctx: &egui::Context) {
        let (tools, ctx) = (self.tools.clone(), ctx.clone());
        std::thread::spawn(move || {
            let found = media::available();
            *lock(&tools) = if found { Tools::Ready } else { Tools::Missing };
            if found {
                // Kept for the export window.
                studio_render::hardware_encoder();
            }
            ctx.request_repaint();
        });
    }

    /// Finds out in the background what the graphics card is good for.
    fn measure_speed(&self, after: Duration, ctx: &egui::Context) {
        let (speed, ctx) = (self.speed.clone(), ctx.clone());
        if std::mem::replace(&mut lock(&speed).1, true) {
            return;
        }
        std::thread::spawn(move || {
            std::thread::sleep(after);
            let found = graphics::measure().unwrap_or_else(|e| {
                crate::report::log(&e);
                Default::default()
            });
            // As the settings are now, which may have changed meanwhile.
            graphics::follow(&current::Settings::load());
            *lock(&speed) = (Some(found), false);
            ctx.request_repaint();
        });
    }

    fn look_for_news(&self, ctx: &egui::Context) {
        let (news, ctx) = (self.news.clone(), ctx.clone());
        std::thread::spawn(move || {
            let found = crate::news::look();
            *lock(&news) = found;
            ctx.request_repaint();
        });
    }

    fn toast(&mut self, kind: Kind, text: impl Into<String>, file: Option<PathBuf>) {
        let text = text.into();
        self.toasts.retain(|t| t.text != text);
        self.toasts.push(Toast { text, kind, since: Instant::now(), file });
        if self.toasts.len() > 4 {
            self.toasts.remove(0);
        }
    }

    fn fail(&mut self, e: impl AsRef<str>) {
        self.toast(Kind::Bad, lang::explain(e.as_ref()), None);
    }

    fn note(&mut self, text: &str) {
        self.toast(Kind::Note, text, None);
    }

    fn open(&mut self, path: PathBuf) {
        self.flush();
        match Store::open(path).and_then(|s| current::set(&s).map(|_| s)) {
            Ok(s) => {
                self.store = s;
                self.forget_chat();
                self.draft.clear();
                self.selected.clear();
                self.time = 0.0;
                self.playing = false;
                self.sound = None;
                self.timeline = timeline::State::default();
                self.reload();
                self.dialog.suit(self.project.design);
            }
            Err(e) => self.fail(e),
        }
    }

    /// Creates a project with a canvas of this size in the home folder and opens it.
    /// A design is a white sheet with its pages in view; a video begins black.
    fn create(&mut self, width: u32, height: u32, design: bool) {
        let path = current::unused(t("مشروع", "Project"));
        let name = path.file_stem().map(|s| s.to_string_lossy().into_owned());
        self.open(path);
        let size = Command::SetCanvas {
            name,
            width: Some(width),
            height: Some(height),
            fps: None,
            duration: Some(if design { 5.0 } else { 10.0 }),
            background: Some(if design { "#ffffff" } else { "#000000" }.into()),
        };
        if let Err(e) = self.store.edit(vec![size, Command::SetDesign { on: design }]) {
            self.fail(e);
        }
        self.reload();
        self.dialog.suit(design);
        self.start = false;
    }

    fn reload(&mut self) {
        self.modified = modified(&self.store);
        match self.store.load() {
            Ok(p) => self.project = p,
            Err(e) => self.fail(e),
        }
        self.selected.retain(|id| self.project.layer(*id).is_some());
    }

    /// The layer shown in the inspector.
    fn current(&self) -> Option<&Layer> {
        self.selected.last().and_then(|id| self.project.layer(*id))
    }

    /// Selects a layer with its group, or `alone`.
    fn select(&mut self, id: u64, add: bool, alone: bool) {
        let off = add && self.selected.contains(&id);
        if !add {
            self.selected.clear();
        }
        let group = self.project.layer(id).map_or(0, |l| l.group);
        let with = |l: &&Layer| l.id != id && group != 0 && !alone && l.group == group;
        let mut ids: Vec<u64> = self.project.layers.iter().filter(with).map(|l| l.id).collect();
        // The one that was clicked leads.
        ids.push(id);
        self.selected.retain(|s| !ids.contains(s));
        if !off {
            self.selected.extend(ids);
        }
    }

    /// Adds the rest of every group of which a part is selected.
    fn whole_groups(&mut self) {
        let chosen = |l: &&Layer| l.group != 0 && self.selected.contains(&l.id);
        let groups: Vec<u64> = self.project.layers.iter().filter(chosen).map(|l| l.group).collect();
        let missing = |l: &&Layer| groups.contains(&l.group) && !self.selected.contains(&l.id);
        let mut all: Vec<u64> = self.project.layers.iter().filter(missing).map(|l| l.id).collect();
        all.append(&mut self.selected);
        self.selected = all;
    }

    /// Whether everything selected is one group already.
    fn grouped(&self) -> bool {
        let mut groups = self.selected.iter().filter_map(|id| self.project.layer(*id)).map(|l| l.group);
        let first = groups.next().unwrap_or(0);
        first != 0 && self.selected.len() > 1 && groups.all(|g| g == first)
    }

    fn group(&mut self, on: bool) {
        let ids = self.selected.clone();
        if on && ids.len() < 2 {
            return self
                .note(t("حدد عنصرين أو أكثر أولًا: Ctrl مع النقر", "Select two or more things first: Ctrl and click"));
        }
        self.change(Command::Group { ids, on });
    }

    /// Makes a layer that draws nothing in the middle of the selected ones, and lets them go along with it.
    fn control(&mut self) {
        let (p, new) = (&self.project, self.project.next_id);
        let all: Vec<&Layer> = self.selected.iter().filter_map(|id| p.layer(*id)).collect();
        let seen = |l: &&&Layer| !matches!(l.content, Content::Audio { .. });
        // What already goes along with one of them comes with that one.
        let first = |l: &&&Layer| !p.parents(l).iter().any(|q| self.selected.contains(&q.id));
        let all: Vec<&Layer> = all.iter().filter(seen).filter(first).copied().collect();
        if all.is_empty() {
            return;
        }
        let middle = |l: &&Layer| Plane::of(p, l, self.time)?.to_canvas([0.0, 0.0]);
        let places: Vec<[f32; 2]> = all.iter().filter_map(middle).collect();
        let mean = |i: usize| places.iter().map(|p| p[i]).sum::<f32>() / places.len().max(1) as f32;
        let layer = LayerSpec {
            content: Content::Control {},
            name: Some(t("تحكم", "Control").into()),
            start: all.iter().map(|l| l.start).reduce(f32::min),
            end: all.iter().map(|l| l.end).reduce(f32::max),
            x: Some(mean(0)),
            y: Some(mean(1)),
            ..LayerSpec::default()
        };
        let link = |l: &&Layer| Command::SetParent { id: l.id, parent: Some(new), t: self.time, fade: false };
        let links: Vec<Command> = all.iter().map(link).collect();
        self.change_all([Command::AddLayer { layer }].into_iter().chain(links).collect());
    }

    /// Selects layers that were just made, copies of others with these groups, and groups them like those.
    fn select_copies(&mut self, from: u64, groups: &[u64]) {
        let mut made: Vec<u64> = self.project.layers.iter().map(|l| l.id).filter(|id| *id >= from).collect();
        made.sort_unstable();
        if made.len() != groups.len() {
            return;
        }
        let mut kinds: Vec<u64> = groups.iter().copied().filter(|g| *g != 0).collect();
        kinds.sort_unstable();
        kinds.dedup();
        let of = |g: u64| made.iter().zip(groups).filter(|m| *m.1 == g).map(|m| *m.0).collect::<Vec<u64>>();
        let commands =
            kinds.into_iter().map(of).filter(|ids| ids.len() > 1).map(|ids| Command::Group { ids, on: true });
        self.change_all(commands.collect());
        self.selected = made;
    }

    /// Shows the change at once; `flush` saves it when the pointer is released.
    fn change(&mut self, command: Command) -> Option<u64> {
        self.change_all(vec![command])
    }

    /// Makes several changes, or none of them. Returns the last layer created, now selected.
    fn change_all(&mut self, commands: Vec<Command>) -> Option<u64> {
        let mut preview = self.project.clone();
        let mut last = None;
        for c in &commands {
            match apply(&mut preview, c.clone()) {
                Ok(created) => last = created.or(last),
                Err(e) => {
                    self.fail(e);
                    return None;
                }
            }
        }
        self.project = preview;
        if let Some(id) = last.filter(|id| self.project.layer(*id).is_some()) {
            self.selected = vec![id];
        }
        for command in commands {
            let key = repeats(&command);
            // An earlier one is replaced only if nothing since then depends on the order.
            let at = self.draft.iter().rposition(|(k, _)| !k.is_empty() && Some(k) == key.as_ref());
            match at.filter(|i| self.draft[*i..].iter().all(|(k, _)| !k.is_empty())) {
                Some(i) => self.draft[i].1 = command,
                None => self.draft.push((key.unwrap_or_default(), command)),
            }
        }
        last
    }

    fn flush(&mut self) {
        if self.draft.is_empty() {
            return;
        }
        // The project grows when something is moved or stretched past its end.
        let end = self.project.content_end();
        if end > self.project.duration + 1e-3 && !self.draft.iter().any(|(_, c)| matches!(c, Command::SetCanvas { .. }))
        {
            self.draft.push((String::new(), files::duration(end)));
        }
        let commands = self.draft.drain(..).map(|(_, c)| c).collect();
        if let Err(e) = self.store.edit(commands) {
            self.fail(e);
        }
        self.reload();
    }

    fn travel(&mut self, forward: bool) {
        self.flush();
        let result = if forward { self.store.redo() } else { self.store.undo() };
        if let Err(e) = result {
            self.fail(e);
        }
        self.reload();
    }

    /// Advances the playhead, following the sound when there is some.
    fn play(&mut self, seconds: f32) {
        if !self.playing {
            self.sound = None;
            return;
        }
        let same = |of: &Project, now: &Project| {
            // A change to the picture alone does not interrupt the sound.
            let heard = |p: &Project| -> Vec<Layer> { p.layers.iter().filter(|l| l.is_media()).cloned().collect() };
            of.duration == now.duration && heard(of) == heard(now)
        };
        // While something is being dragged the sound goes on as it was.
        let held = self.sound.is_some() && !self.draft.is_empty();
        if !held && self.sound.as_ref().is_none_or(|s| !same(&s.of, &self.project)) {
            self.sound = None;
            let player = player::Player::start(&self.project, self.store.dir(), self.time).unwrap_or_else(|e| {
                self.fail(e);
                None
            });
            self.sound = Some(Sound { of: self.project.clone(), player });
        }
        match self.sound.as_ref().and_then(|s| s.player.as_ref()) {
            Some(player) => self.time = player.time(),
            None => self.time += seconds,
        }
        if self.time >= self.project.duration {
            self.sound = None;
            self.time = 0.0;
            // A recording ends with the project instead of starting over.
            self.playing = self.recorder.is_none();
        }
    }

    fn seek(&mut self, t: f32) {
        self.time = t.clamp(0.0, self.project.duration);
        self.sound = None;
    }

    /// Moves by whole frames.
    fn step(&mut self, frames: f32) {
        self.playing = false;
        let fps = self.project.fps as f32;
        self.seek(((self.time * fps).round() + frames) / fps);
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
                    *lock(&out) = Some(peaks);
                    ctx.request_repaint();
                });
                wave
            })
            .clone()
    }

    /// Beats of a music file, or None while it is listened to.
    fn beats(&mut self, path: &str, ctx: &egui::Context) -> Option<Result<Vec<f32>, String>> {
        let file = self.store.dir().join(path);
        let start = || {
            let beats = Beats::default();
            let (out, ctx, file) = (beats.clone(), ctx.clone(), file.clone());
            std::thread::spawn(move || {
                let found = studio_render::beats::find(&file);
                *lock(&out) = Some(found);
                ctx.request_repaint();
            });
            beats
        };
        let beats = self.beats.entry(file.clone()).or_insert_with(start);
        let found = lock(beats).clone();
        found
    }

    /// Beats in project time of every sound that is heard, as far as they are known.
    fn beat_times(&mut self, ctx: &egui::Context) -> Vec<f32> {
        let sound = |l: &&Layer| matches!(l.content, Content::Audio { .. }) && !l.muted && l.freeze.is_none();
        let layers: Vec<Layer> = self.project.layers.iter().filter(sound).cloned().collect();
        let mut times = Vec::new();
        for l in layers {
            let Some(path) = library::file_of(&l).map(str::to_string) else { continue };
            if let Some(Ok(beats)) = self.beats(&path, ctx) {
                times.extend(rhythm::in_project(&l, &beats));
            }
        }
        times
    }

    /// Cuts the selected layers at the playhead, or every layer there if none is selected.
    fn split(&mut self) {
        let t = self.time;
        let under = |l: &&Layer| t > l.start + 0.01 && t < l.end - 0.01 && !l.locked;
        let chosen = |l: &&Layer| self.selected.is_empty() || self.selected.contains(&l.id);
        let ids: Vec<u64> = self.project.layers.iter().filter(under).filter(chosen).map(|l| l.id).collect();
        if ids.is_empty() {
            self.note(t_cut());
            return;
        }
        self.change_all(ids.into_iter().map(|id| Command::Split { id, t }).collect());
    }

    /// Selected layers that are not locked.
    fn free(&self) -> Vec<u64> {
        let free = |id: &&u64| self.project.layer(**id).is_some_and(|l| !l.locked);
        self.selected.iter().filter(free).copied().collect()
    }

    fn delete(&mut self, close_gap: bool) {
        let mut ids = self.free();
        // Later clips first, so that closing a gap does not disturb the next one.
        ids.sort_by(|a, b| {
            let start = |id| self.project.layer(id).map_or(0.0, |l| l.start);
            start(*b).total_cmp(&start(*a))
        });
        let make = |id| if close_gap { Command::RippleDelete { id } } else { Command::RemoveLayer { id } };
        self.change_all(ids.into_iter().map(make).collect());
        self.selected.retain(|id| self.project.layer(*id).is_some());
    }

    fn duplicate(&mut self) {
        let mut commands: Vec<Command> = self.selected.iter().map(|id| Command::DuplicateLayer { id: *id }).collect();
        // A copy of a parent and its child: the one goes along with the other.
        let place = |id: u64| self.selected.iter().position(|s| *s == id).map(|i| self.project.next_id + i as u64);
        for id in &self.selected {
            let link = self.project.layer(*id).and_then(|l| l.parent.as_ref());
            if let Some((link, parent)) = link.and_then(|q| Some((q, place(q.layer)?))) {
                let (id, parent) = (place(*id).unwrap_or(0), Some(parent));
                commands.push(Command::SetParent { id, parent, t: self.time, fade: link.fade });
            }
        }
        let groups: Vec<u64> = self.selected.iter().filter_map(|id| self.project.layer(*id)).map(|l| l.group).collect();
        let from = self.project.next_id;
        if self.change_all(commands).is_some() {
            self.select_copies(from, &groups);
        }
    }

    /// Puts the selected layers on the clipboard, where another project can pick them up too.
    fn copy(&mut self, ctx: &egui::Context) {
        let layers: Vec<&Layer> = self.project.layers.iter().filter(|l| self.selected.contains(&l.id)).collect();
        let first = layers.iter().map(|l| l.start).fold(f32::MAX, f32::min);
        // Each stays where it is without its parent. Parents that come along are named, and linked again there.
        let alone = |l: &Layer| {
            let parent = l.parent.clone().filter(|q| self.selected.contains(&q.layer));
            Layer { parent, ..links::set_free(&self.project, l, first) }
        };
        let layers: Vec<Layer> = layers.into_iter().map(alone).collect();
        if !layers.is_empty() {
            ctx.copy_text(serde_json::to_string(&layers).unwrap_or_default());
        }
    }

    fn paste(&mut self, text: &str) {
        let Ok(layers) = serde_json::from_str::<Vec<Layer>>(text) else { return };
        let first = layers.iter().map(|l| l.start).fold(f32::MAX, f32::min);
        let (time, from) = (self.time, self.project.next_id);
        let groups: Vec<u64> = layers.iter().map(|l| l.group).collect();
        let place = |id: u64| layers.iter().position(|l| l.id == id).map(|i| from + i as u64);
        let linked = |(i, l): (usize, &Layer)| {
            let q = l.parent.as_ref()?;
            Some(Command::SetParent { id: from + i as u64, parent: Some(place(q.layer)?), t: time, fade: q.fade })
        };
        let links: Vec<Command> = layers.iter().enumerate().filter_map(linked).collect();
        let commands = layers.into_iter().map(|l| Command::Paste { start: time + l.start - first, layer: Box::new(l) });
        let commands = commands.chain(links).collect();
        if self.change_all(commands).is_some() {
            self.select_copies(from, &groups);
        }
    }

    /// A path the project keeps: relative when the file is beside it.
    fn keep(&self, path: &Path) -> String {
        path.strip_prefix(self.store.dir()).unwrap_or(path).to_string_lossy().into_owned()
    }

    /// Lists files in the library. Returns those that can be used.
    fn import(&mut self, mut paths: Vec<PathBuf>) -> Vec<String> {
        if let Some(i) = paths.iter().position(|p| facts::extension(p) == sheets::KIND) {
            let pdf = paths.remove(i);
            match sheets::Sheets::open(&pdf) {
                Ok(s) => self.sheets = Some((pdf, s.count(), 1, s.count())),
                Err(e) => self.fail(e),
            }
        }
        if let Some(i) = paths.iter().position(|p| facts::extension(p) == layered::KIND) {
            self.psd = Some((paths.remove(i), crate::layers::Wish { whole: false, here: false }));
        }
        let known = |p: &PathBuf| {
            let kind = facts::extension(p);
            [&media::IMAGES[..], &media::VIDEOS, &media::SOUNDS].iter().any(|k| k.contains(&kind.as_str()))
        };
        let (good, bad): (Vec<_>, Vec<_>) = paths.into_iter().partition(known);
        if !bad.is_empty() {
            self.toast(
                Kind::Bad,
                t("بعض الملفات من نوع غير مدعوم", "Some files are of a type that is not supported"),
                None,
            );
        }
        let paths: Vec<String> = good.iter().map(|p| self.keep(p)).collect();
        if !paths.is_empty() {
            self.change(Command::AddMedia { paths: paths.clone() });
        }
        paths
    }

    /// Puts a file on the timeline: at `at` on a row of its own, or after the last clip.
    fn place(&mut self, path: &str, at: Option<f32>) {
        let kind = facts::extension(Path::new(path));
        let sound = media::SOUNDS.contains(&kind.as_str());
        let picture = media::IMAGES.contains(&kind.as_str());
        let path = path.to_string();
        let content = if sound {
            Content::Audio { path, offset: 0.0, volume: 1.0 }
        } else if picture {
            Content::Image { path }
        } else {
            Content::Video { path, offset: 0.0, volume: 1.0 }
        };
        // Videos and pictures follow each other on the lowest row that holds any.
        let visual = |l: &&Layer| matches!(l.content, Content::Video { .. } | Content::Image { .. });
        let row = self.project.layers.iter().find(visual).map(Layer::row).filter(|_| at.is_none() && !sound);
        let after = self.project.layers.iter().filter(|l| Some(l.row()) == row).map(|l| l.end).fold(0.0, f32::max);
        let start = at.unwrap_or(if sound { self.time } else { after });
        // On a still page pictures lie on each other instead.
        let still = picture && at.is_none() && self.project.design;
        let (row, start) = if still { (None, 0.0) } else { (row, start) };
        let end = picture.then_some(if still { self.project.duration } else { start + 4.0 });
        let first = self.project.layers.is_empty() && !still;
        let layer = LayerSpec { content, start: Some(start), end, track: row, ..LayerSpec::default() };
        let commands = files::complete(&self.project, self.store.dir(), vec![Command::AddLayer { layer }]);
        if self.change_all(commands).is_some() {
            if first {
                // The first clip sets the length.
                self.change(files::duration(self.project.content_end()));
            }
            if at.is_none() {
                self.time = start;
            }
        }
    }

    /// Where a new text or shape goes: from the playhead, for four seconds. On a still page, all the time.
    fn slot(&self) -> (f32, f32) {
        if self.project.design {
            return (0.0, self.project.duration);
        }
        let start = if self.time >= self.project.duration - 0.1 { 0.0 } else { self.time };
        (start, (start + 4.0).min(self.project.duration.max(start + 0.5)))
    }

    fn export_to(
        &mut self,
        out: PathBuf,
        options: studio_render::Options,
        film: Option<studio_render::Film>,
        ctx: egui::Context,
    ) {
        self.export_with(Job::Export, ctx, move |p, base, go_on| {
            match film {
                Some(film) => studio_render::export_film(p, base, &out, options, film, go_on),
                None => studio_render::export(p, base, &out, options, go_on),
            }
            .map(|_| (out, 1))
        });
    }

    /// Exports each size to its own file in a folder, beside any earlier ones.
    fn export_sizes(
        &mut self,
        folder: &Path,
        sizes: &[(u32, u32)],
        fill: bool,
        options: studio_render::Options,
        ctx: egui::Context,
    ) {
        let name = &self.project.name;
        let files: Vec<_> =
            sizes.iter().map(|s| (free_file(folder, &format!("{name} {}x{}", s.0, s.1), "mp4"), *s)).collect();
        let Some(last) = files.last().map(|f| f.0.clone()) else { return };
        self.export_with(Job::Export, ctx, move |p, base, go_on| {
            studio_render::export_sizes(p, base, &files, fill, options, go_on).map(|_| (last, files.len()))
        });
    }

    fn export_pdf(&mut self, out: PathBuf, ids: Vec<u64>, print: bool, ctx: egui::Context) {
        self.export_with(Job::Export, ctx, move |p, base, go_on| {
            studio_render::export_pdf(p, base, &ids, print, &out, go_on).map(|_| (out, 1))
        });
    }

    /// Saves each page as a picture of its own in a folder, beside any earlier ones.
    fn export_pages(&mut self, folder: &Path, ids: &[u64], print: bool, ctx: egui::Context) {
        let (all, name) = (self.project.page_ids(), &self.project.name);
        let number = |id: &u64| all.iter().position(|i| i == id).unwrap_or(0) + 1;
        let files: Vec<_> =
            ids.iter().map(|id| (free_file(folder, &format!("{name} {}", number(id)), "png"), *id)).collect();
        let Some(last) = files.last().map(|f| f.0.clone()) else { return };
        self.export_with(Job::Export, ctx, move |p, base, go_on| {
            studio_render::export_pictures(p, base, &files, print, go_on).map(|_| (last, files.len()))
        });
    }

    /// Exports on another thread. `work` returns the last file and how many there are.
    fn export_with(
        &mut self,
        job: Job,
        ctx: egui::Context,
        work: impl FnOnce(&Project, &Path, &mut dyn FnMut(f32) -> bool) -> Result<(PathBuf, usize), String> + Send + 'static,
    ) {
        let state = Arc::new(Mutex::new(Export { job, progress: 0.0, cancel: false, done: None }));
        self.export = Some(state.clone());
        self.playing = false;
        let (project, base) = (self.project.clone(), self.store.dir().to_path_buf());
        std::thread::spawn(move || {
            let result = work(&project, &base, &mut |done| {
                let mut s = lock(&state);
                s.progress = done;
                ctx.request_repaint();
                !s.cancel
            });
            lock(&state).done = Some(result);
            ctx.request_repaint();
        });
    }

    /// Puts the project and everything it uses in one file.
    fn pack(&mut self, out: PathBuf, ctx: egui::Context) {
        self.flush();
        self.export_with(Job::Pack, ctx, move |p, base, go_on| pack::pack(p, base, &out, go_on).map(|_| (out, 1)));
    }

    /// Opens a project that is packed in one file.
    fn unpack(&mut self, file: PathBuf, ctx: egui::Context) {
        if self.export.is_some() {
            return self.note(t("انتظر حتى ينتهي الحفظ الجاري", "Wait until the present export is done"));
        }
        self.export_with(Job::Unpack, ctx, move |_, _, go_on| {
            pack::unpack(&file, &current::home(), go_on).map(|p| (p, 1))
        });
    }

    fn finish_recording(&mut self) {
        let Some(recorder) = self.recorder.take() else { return };
        self.playing = false;
        let at = recorder.at;
        match recorder.stop() {
            Ok(path) => {
                let path = self.keep(&path);
                self.place(&path, Some(at));
                self.toast(Kind::Good, t("أُضيف التسجيل إلى المشروع", "The recording is on the timeline"), None);
            }
            Err(e) => self.fail(e),
        }
    }

    fn shortcuts(&mut self, ctx: &egui::Context) {
        use egui::{Key, KeyboardShortcut, Modifiers};
        if ctx.egui_wants_keyboard_input() || ctx.memory(|m| m.top_modal_layer().is_some()) {
            return;
        }
        if self.hand_keys(ctx) {
            return;
        }
        let pressed = |m, k| ctx.input_mut(|i| i.consume_shortcut(&KeyboardShortcut::new(m, k)));
        let (none, shift, command) = (Modifiers::NONE, Modifiers::SHIFT, Modifiers::COMMAND);
        if pressed(command | shift, Key::Z) || pressed(command, Key::Y) {
            self.travel(true);
        } else if pressed(command, Key::Z) {
            self.travel(false);
        }
        if pressed(command, Key::E) {
            self.dialog.export = true;
        }
        if pressed(command, Key::N) {
            self.flush();
            self.start = true;
        }
        if pressed(command, Key::O) {
            self.open_dialog(ctx);
        }
        if pressed(command, Key::D) {
            self.duplicate();
        }
        if pressed(command | shift, Key::G) {
            self.group(false);
        } else if pressed(command, Key::G) {
            self.group(true);
        }
        if pressed(command, Key::A) {
            self.selected = self.project.layers.iter().map(|l| l.id).collect();
        }
        if pressed(none, Key::F1) {
            self.dialog.keys = true;
        }
        if pressed(none, Key::Space) {
            self.playing = !self.playing;
        }
        if pressed(none, Key::S) || pressed(command, Key::B) {
            self.split();
        }
        if pressed(shift, Key::Delete) {
            self.delete(true);
        } else if pressed(none, Key::Delete) || pressed(none, Key::Backspace) {
            self.delete(false);
        }
        if pressed(none, Key::K) {
            self.add_keys();
        }
        for (key, frames) in [(Key::ArrowLeft, -1.0), (Key::ArrowRight, 1.0)] {
            if pressed(shift, key) {
                self.step(frames * self.project.fps as f32);
            } else if pressed(none, key) {
                self.step(frames);
            }
        }
        if pressed(none, Key::PageDown) {
            self.turn_page(1);
        } else if pressed(none, Key::PageUp) {
            self.turn_page(-1);
        }
        if pressed(none, Key::Home) {
            self.seek(0.0);
        }
        if pressed(none, Key::End) {
            self.seek(self.project.duration);
        }
        if pressed(none, Key::Escape) {
            self.selected.clear();
            self.brush.on = false;
        }
        for event in ctx.input(|i| i.events.clone()) {
            match event {
                egui::Event::Copy => self.copy(ctx),
                egui::Event::Cut => {
                    self.copy(ctx);
                    self.delete(false);
                }
                egui::Event::Paste(text) => self.paste(&text),
                _ => {}
            }
        }
    }

    /// Marks the present place, size, turn and opacity of the selected layer as keyframes.
    fn add_keys(&mut self) {
        let Some(l) = self.current().cloned() else { return };
        let t = self.time;
        let sound = matches!(l.content, Content::Audio { .. });
        let mut props = if sound { vec![Prop::Volume] } else { Prop::ALL[..5].to_vec() };
        // Depth too, once it is used.
        let used = |p: &Prop| !sound && *l.track(*p) != Track::fixed(0.0);
        props.extend(Prop::DEPTH.into_iter().filter(used));
        props.extend(l.text_path.as_ref().map(|_| Prop::Along));
        let key = |p: &Prop| {
            let track = l.track(*p);
            let ease = track.keys.iter().rev().find(|k| k.t <= t).map_or(Ease::default(), |k| k.ease);
            Command::Keyframe { id: l.id, prop: *p, t, value: track.at(t), ease }
        };
        self.change_all(props.iter().map(key).collect());
    }

    fn open_dialog(&mut self, ctx: &egui::Context) {
        let kinds = ["json", pack::KIND];
        let dialog = rfd::FileDialog::new().add_filter("Motion Studio", &kinds).set_directory(current::home());
        if let Some(path) = dialog.pick_file() {
            self.open_file(path, ctx);
        }
    }

    fn open_file(&mut self, path: PathBuf, ctx: &egui::Context) {
        if facts::extension(&path) == pack::KIND {
            return self.unpack(path, ctx.clone());
        }
        self.open(path);
        self.start = false;
    }

    /// Files dropped from outside go to the library and onto the timeline.
    fn dropped(&mut self, ctx: &egui::Context) {
        let files: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).collect());
        if files.is_empty() {
            return;
        }
        let (fonts, files): (Vec<_>, Vec<_>) = files.into_iter().partition(|f| studio_render::fonts::is_font(f));
        self.add_fonts(&fonts);
        if files.is_empty() {
            return;
        }
        if let [one] = &files[..] {
            let kind = facts::extension(one);
            if kind == "json" || kind == pack::KIND {
                return self.open_file(one.clone(), ctx);
            }
            if kind == studio_render::lut::KIND {
                return self.add_lut(one);
            }
            if kind == "srt" || kind == "vtt" {
                self.subtitles(one);
                return;
            }
        }
        for path in self.import(files) {
            self.place(&path, None);
        }
        self.section = Section::Media;
    }

    /// Keeps the user's own fonts for every project, and gives the last one to the selected text.
    fn add_fonts(&mut self, files: &[PathBuf]) {
        let mut last = None;
        for f in files {
            match studio_render::fonts::add(f) {
                Ok(name) => last = Some(name),
                Err(e) => self.fail(e),
            }
        }
        let Some(name) = last else { return };
        lock(&self.fonts).0 = studio_render::fonts::added();
        self.toast(Kind::Good, format!("{} {name}", t("أُضيف الخط", "Added the font")), None);
        let text = self.current().filter(|l| !l.locked).map(|l| (l.id, l.content.clone()));
        if let Some((id, Content::Text { text, size, color, .. })) = text {
            let mut c = update(id);
            if let Command::UpdateLayer { content, .. } = &mut c {
                *content = Some(Content::Text { text, size, color, font: name });
            }
            self.change(c);
        }
    }

    /// Puts a colour file on the selected layers, if it can be read.
    fn add_lut(&mut self, file: &Path) {
        if let Err(e) = studio_render::lut::Lut::open(file) {
            return self.fail(e);
        }
        let path = self.keep(file);
        let commands = self.free().into_iter().filter_map(|id| {
            let mut effects = self.project.layer(id)?.effects.clone();
            effects.push(Effect::Lut { path: path.clone(), amount: 1.0 });
            Some(Command::SetEffects { id, effects })
        });
        let commands: Vec<Command> = commands.collect();
        if commands.is_empty() {
            return self.note(t("حدد مقطعًا في الخط الزمني أولًا", "Select a clip on the timeline first"));
        }
        self.change_all(commands);
        self.inspector.tab = inspector::Tab::Effects;
    }

    fn subtitles(&mut self, path: &Path) {
        let captions = std::fs::read(path).map(|d| parse_srt(&String::from_utf8_lossy(&d))).unwrap_or_default();
        if captions.is_empty() {
            self.toast(Kind::Bad, t("لم أجد نصوصًا في هذا الملف", "There are no subtitles in this file"), None);
            return;
        }
        self.add_captions(captions);
    }
}

/// A file in the folder with this name, or with a number after it if that is taken.
fn free_file(folder: &Path, name: &str, kind: &str) -> PathBuf {
    let first = folder.join(format!("{name}.{kind}"));
    let more = (2..1000).map(|i| folder.join(format!("{name} ({i}).{kind}")));
    std::iter::once(first.clone()).chain(more).find(|f| !f.exists()).unwrap_or(first)
}

fn t_cut() -> &'static str {
    t("ضع خط الوقت فوق المقطع الذي تريد قصّه", "Put the playhead over the clip to cut")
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
            if let Some(why) = studio_render::gpu::trouble().filter(|_| !self.card_lost) {
                self.card_lost = true;
                crate::report::log(&format!("graphics card: {why}"));
                self.note(t(
                    "توقف كرت الشاشة عن العمل، فأكمل المعالج الرسم",
                    "The graphics card stopped working, so the processor draws now",
                ));
            }
            if let Ok(s) = current::open() {
                if s.path != self.store.path {
                    self.open(s.path);
                    self.start = false;
                }
            }
            if modified(&self.store) != self.modified {
                self.reload();
            }
        }
        ctx.request_repaint_after(std::time::Duration::from_millis(300));
        self.thumbs.update(&ctx);
        self.show_brand(&ctx);
        if *lock(&self.tools) == Tools::Installed {
            *lock(&self.tools) = Tools::Ready;
            self.thumbs.retry();
        }
        self.follow_assistant(&ctx);
        self.follow_speech();
        self.follow_work();

        let now = Instant::now();
        self.play((now - self.last_tick).as_secs_f32().min(0.25));
        if self.playing {
            ctx.request_repaint();
        }
        self.last_tick = now;
        self.time = self.time.clamp(0.0, self.project.duration);
        if self.recorder.is_some() && !self.playing {
            self.finish_recording();
        }
        self.dropped(&ctx);

        let plain = egui::Frame::new().fill(theme::PANEL).inner_margin(egui::Margin::symmetric(10, 6));
        if self.start {
            self.news_bar(ui);
            egui::CentralPanel::default()
                .frame(egui::Frame::new().fill(theme::BACK))
                .show(ui, |ui| self.start_page(ui));
        } else {
            self.shortcuts(&ctx);
            egui::Panel::top("top").exact_size(50.0).frame(plain).show(ui, |ui| self.topbar(ui));
            self.news_bar(ui);
            let tall = ctx.content_rect().height();
            egui::Panel::bottom("timeline")
                .resizable(true)
                .default_size((tall * 0.32).clamp(190.0, 360.0))
                .size_range(150.0..=tall * 0.6)
                .frame(egui::Frame::new().fill(theme::PANEL))
                .show(ui, |ui| self.timeline(ui));
            if self.project.design || !self.project.pages.is_empty() {
                let bare = egui::Frame::new().fill(theme::PANEL);
                egui::Panel::bottom("pages").exact_size(84.0).frame(bare).show(ui, |ui| self.page_strip(ui));
            }
            // The library is on the side where reading starts.
            let (near, far) = (360.0, 312.0);
            let bare = egui::Frame::new().fill(theme::PANEL);
            let library = |ui: &mut egui::Ui, app: &mut Self| app.library(ui);
            let inspector = |ui: &mut egui::Ui, app: &mut Self| app.inspector(ui);
            if lang::rtl() {
                egui::Panel::right("library").exact_size(near).frame(bare).show(ui, |ui| library(ui, self));
                egui::Panel::left("inspector").exact_size(far).frame(bare).show(ui, |ui| inspector(ui, self));
            } else {
                egui::Panel::left("library").exact_size(near).frame(bare).show(ui, |ui| library(ui, self));
                egui::Panel::right("inspector").exact_size(far).frame(bare).show(ui, |ui| inspector(ui, self));
            }
            egui::CentralPanel::default().frame(egui::Frame::new().fill(theme::BACK)).show(ui, |ui| self.canvas(ui));
        }
        self.dialogs(&ctx);
        self.show_toasts(&ctx);

        // One undo step per drag, or per visit to a text field.
        if !ctx.input(|i| i.pointer.any_down()) && !ctx.egui_wants_keyboard_input() {
            self.flush();
        }
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.finish_recording();
        self.flush();
    }
}
