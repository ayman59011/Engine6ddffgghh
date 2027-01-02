//! Pictures are decoded in Rust. Video and sound go through the ffmpeg program.
use crate::cutout::Find;
use crate::vector;
use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{sync_channel, Receiver};
use std::time::SystemTime;
use tiny_skia::{IntSize, Pixmap};

/// The largest video.
const MAX_PIXELS: u64 = 4096 * 4096;

/// The `ffmpeg` or `ffprobe` beside this program if there is one, else on PATH.
pub fn tool(name: &str) -> Command {
    let file = format!("{name}{}", std::env::consts::EXE_SUFFIX);
    let beside = std::env::current_exe().ok().and_then(|e| Some(e.parent()?.join(&file))).filter(|p| p.is_file());
    #[cfg(windows)]
    let beside = beside.or_else(|| winget(&file));
    #[allow(unused_mut)]
    let mut command = Command::new(beside.unwrap_or_else(|| file.into()));
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut command, 0x0800_0000); // no console window
    command
}

/// The sound of an MP4. The way of coding is named because the one that ffmpeg 9 prefers never ends when a
/// tone follows silence.
pub(crate) const AAC: [&str; 6] = ["-c:a", "aac", "-aac_coder", "twoloop", "-b:a", "192k"];

/// Deletes an unfinished file. Windows can hold it for a moment after ffmpeg was stopped.
pub(crate) fn discard(file: &Path) {
    for _ in 0..40 {
        match std::fs::remove_file(file) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            _ => return,
        }
    }
}

/// Where winget puts ffmpeg. A program that is already running does not see the new PATH.
#[cfg(windows)]
fn winget(file: &str) -> Option<PathBuf> {
    let root = PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("Microsoft").join("WinGet");
    let link = root.join("Links").join(file);
    if link.is_file() {
        return Some(link);
    }
    let folders = |dir: PathBuf| std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path());
    folders(root.join("Packages"))
        .filter(|p| p.file_name().is_some_and(|n| n.to_string_lossy().starts_with("Gyan.FFmpeg")))
        .flat_map(folders)
        .map(|p| p.join("bin").join(file))
        .find(|p| p.is_file())
}

/// Whether video and sound can be used on this computer.
pub fn available() -> bool {
    let runs = |name| {
        tool(name).arg("-version").stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success())
    };
    runs("ffmpeg") && runs("ffprobe")
}

/// An input argument that ffmpeg reads as a plain local file.
pub fn input(path: &Path) -> std::ffi::OsString {
    let mut s = std::ffi::OsString::from("file:");
    s.push(path);
    s
}

pub struct Info {
    pub width: u32,
    pub height: u32,
    pub has_audio: bool,
    /// Seconds, or 0 if the file does not say.
    pub duration: f32,
}

pub fn probe(path: &Path) -> Result<Info, String> {
    if !path.is_file() {
        return Err(format!("file not found: {}", path.display()));
    }
    let out = tool("ffprobe")
        .args(["-v", "error", "-protocol_whitelist", "file,pipe", "-show_streams", "-show_format", "-of", "json"])
        .arg(input(path))
        .output()
        .map_err(|e| format!("video and audio need ffmpeg installed ({e})"))?;
    let json: serde_json::Value = serde_json::from_slice(&out.stdout).map_err(|e| e.to_string())?;
    let streams = json["streams"].as_array().ok_or("not a media file")?;
    let mut info = Info { width: 0, height: 0, has_audio: false, duration: 0.0 };
    info.duration = json["format"]["duration"].as_str().and_then(|d| d.parse().ok()).unwrap_or(0.0);
    for s in streams {
        match s["codec_type"].as_str() {
            Some("audio") => info.has_audio = true,
            Some("video") if info.width == 0 => {
                info.width = s["width"].as_u64().unwrap_or(0) as u32;
                info.height = s["height"].as_u64().unwrap_or(0) as u32;
                // Phones store portrait video sideways; ffmpeg turns it upright.
                let turned = s["side_data_list"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|d| d["rotation"].as_i64())
                    .any(|r| r.rem_euclid(180) == 90);
                if turned {
                    std::mem::swap(&mut info.width, &mut info.height);
                }
            }
            _ => {}
        }
    }
    Ok(info)
}

/// What a new version of a video needs to look like the old one.
pub(crate) struct Look {
    /// Frames a second, as ffmpeg writes it, and as a number.
    pub rate: String,
    pub fps: f32,
    /// Options that say how its colours are meant.
    pub colors: Vec<(&'static str, String)>,
}

pub(crate) fn look(path: &Path) -> Look {
    let usual = || Look { rate: "30".into(), fps: 30.0, colors: Vec::new() };
    let wish = "stream=avg_frame_rate,color_space,color_primaries,color_transfer";
    let out = tool("ffprobe")
        .args(["-v", "error", "-protocol_whitelist", "file,pipe", "-select_streams", "V:0"])
        .args(["-show_entries", wish, "-of", "json"])
        .arg(input(path))
        .output();
    let json: Option<serde_json::Value> = out.ok().and_then(|o| serde_json::from_slice(&o.stdout).ok());
    let Some(json) = json else { return usual() };
    let stream = &json["streams"][0];
    let word = |name: &str| stream[name].as_str().unwrap_or_default().to_string();
    let rate = word("avg_frame_rate");
    let fps = rate.split_once('/').and_then(|(a, b)| Some(a.parse::<f32>().ok()? / b.parse::<f32>().ok()?));
    let mut look = usual();
    if let Some(fps) = fps.filter(|f| (1.0..=120.0).contains(f)) {
        (look.rate, look.fps) = (rate, fps);
    }
    let options =
        [("-colorspace", "color_space"), ("-color_primaries", "color_primaries"), ("-color_trc", "color_transfer")];
    for (option, name) in options {
        let value = word(name);
        if !value.is_empty() && value != "unknown" && value != "reserved" {
            look.colors.push((option, value));
        }
    }
    look
}

/// Makes ffmpeg decode on the graphics card. What the card cannot decode, ffmpeg does itself.
pub(crate) const CARD: [&str; 2] = ["-hwaccel", if cfg!(windows) { "d3d11va" } else { "auto" }];

static ON_CARD: AtomicBool = AtomicBool::new(false);

/// Large videos are decoded on the graphics card from now on, or no longer.
pub fn read_on_card(yes: bool) {
    ON_CARD.store(yes, Ordering::Relaxed);
}

const NO_FRAME: &str = "the video has no frame here";

/// Reads one video's frames in order, restarting only to jump.
struct Decoder {
    path: PathBuf,
    fps: u32,
    child: Child,
    /// Read ahead on another thread, so that the next frame is ready when it is asked for.
    frames: Receiver<Pixmap>,
    size: (u32, u32),
    /// Number of the frame that `frames` yields next.
    next: u64,
    last: Option<(u64, Pixmap)>,
}

impl Drop for Decoder {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Decoder {
    fn start(path: &Path, fps: u32, frame: u64, size: (u32, u32), card: bool) -> Result<Self, String> {
        let mut child = tool("ffmpeg")
            .args(if card { &CARD[..] } else { &[] })
            .args(["-v", "quiet", "-nostdin", "-protocol_whitelist", "file,pipe", "-ss"])
            .arg(format!("{:.4}", frame as f64 / fps as f64))
            .arg("-i")
            .arg(input(path))
            .args(["-an", "-vf", &format!("fps={fps},scale={}:{}", size.0, size.1)])
            .args(["-f", "rawvideo", "-pix_fmt", "rgba", "pipe:1"])
            .stdout(Stdio::piped())
            .spawn()
            .map_err(|e| format!("video needs ffmpeg installed ({e})"))?;
        let mut out = child.stdout.take().ok_or("no video output")?;
        let (send, frames) = sync_channel(2);
        std::thread::spawn(move || loop {
            let mut data = vec![0; size.0 as usize * size.1 as usize * 4];
            let Some(pix) = out.read_exact(&mut data).ok().and_then(|()| premultiply(data, size.0, size.1).ok()) else {
                break;
            };
            if send.send(pix).is_err() {
                break;
            }
        });
        Ok(Self { path: path.to_path_buf(), fps, child, frames, size, next: frame, last: None })
    }

    /// The frame numbered `want`, or the last one if the video is shorter.
    fn read(&mut self, want: u64) -> Result<Pixmap, String> {
        while self.next <= want {
            let Ok(pix) = self.frames.recv() else { break };
            self.last = Some((self.next, pix));
            self.next += 1;
        }
        self.last.as_ref().map(|(_, p)| p.clone()).ok_or_else(|| NO_FRAME.into())
    }
}

fn premultiply(mut data: Vec<u8>, w: u32, h: u32) -> Result<Pixmap, String> {
    for px in data.as_chunks_mut::<4>().0 {
        let a = px[3] as u16;
        if a != 255 {
            for c in &mut px[..3] {
                *c = ((*c as u16 * a + 127) / 255) as u8;
            }
        }
    }
    IntSize::from_wh(w, h).and_then(|s| Pixmap::from_vec(data, s)).ok_or_else(|| "bad picture size".into())
}

/// Number of the frame that shows `seconds` into a file.
pub fn frame_number(seconds: f32, fps: u32) -> u64 {
    (seconds as f64 * fps as f64 + 1e-3).floor() as u64
}

/// Mark the decoders of a layer's cut-out and skin, next to that of its video.
const CUTOUT: u64 = 1 << 63;
const SKIN: u64 = 1 << 62;

/// Frames read together when a video plays backwards.
const BACKWARDS: u64 = 12;

/// Frames read ahead for playing backwards: which file, rate and size, and the first frame's number.
type Batch = ((PathBuf, u32, (u32, u32)), u64, Vec<Pixmap>);

#[derive(Default)]
pub struct Media {
    images: HashMap<PathBuf, (Option<SystemTime>, f32, Pixmap)>,
    sizes: HashMap<PathBuf, (u32, u32)>,
    videos: HashMap<u64, Decoder>,
    batches: HashMap<u64, Batch>,
    /// The last frame of each file at a rate, once a clip went past it.
    ends: HashMap<(PathBuf, u32), u64>,
}

/// Number of the last frame of a file that ends before frame `want`.
fn last_frame(path: &Path, want: u64, fps: u32, size: (u32, u32)) -> Result<u64, String> {
    let near = want.min(frame_number(probe(path)?.duration, fps));
    // The sound can be longer than the picture, so it may take a few steps back.
    for seconds in [1, 5, 30] {
        let mut decoder = Decoder::start(path, fps, near.saturating_sub(seconds * fps as u64), size, false)?;
        if decoder.read(want).is_ok() {
            return decoder.last.as_ref().map(|l| l.0).ok_or_else(|| NO_FRAME.into());
        }
    }
    Err(NO_FRAME.into())
}

fn scaled(v: u32, density: f32) -> u32 {
    ((v as f32 * density).round() as u32).max(1)
}

impl Media {
    /// Closes the decoders of other layers.
    pub fn keep(&mut self, wanted: impl Fn(u64) -> bool) {
        self.videos.retain(|id, _| wanted(*id & !(CUTOUT | SKIN)));
        self.batches.retain(|id, _| wanted(*id & !(CUTOUT | SKIN)));
    }

    /// The picture at `density` times its size.
    pub fn image(&mut self, path: &Path, density: f32) -> Result<Pixmap, String> {
        let changed =
            std::fs::metadata(path).map_err(|_| format!("file not found: {}", path.display()))?.modified().ok();
        if let Some((when, d, pix)) = self.images.get(path) {
            if *when == changed && *d == density {
                return Ok(pix.clone());
            }
        }
        if vector::is_one(path) {
            let pix = vector::draw(path, density)?;
            self.images.insert(path.to_path_buf(), (changed, density, pix.clone()));
            return Ok(pix);
        }
        let (w, h) = image::image_dimensions(path).map_err(|e| e.to_string())?;
        if w as u64 * h as u64 > MAX_PIXELS * 3 {
            return Err("the picture is larger than 50 megapixels".into());
        }
        let mut picture = image::open(path).map_err(|e| e.to_string())?;
        if density < 1.0 {
            picture = picture.thumbnail_exact(scaled(w, density), scaled(h, density));
        }
        let (w, h) = (picture.width(), picture.height());
        let pix = premultiply(picture.to_rgba8().into_raw(), w, h)?;
        self.images.insert(path.to_path_buf(), (changed, density, pix.clone()));
        Ok(pix)
    }

    /// Frame `want` of a video at `density` times its size.
    pub fn video(
        &mut self,
        layer: u64,
        path: &Path,
        want: u64,
        fps: u32,
        density: f32,
        backwards: bool,
    ) -> Result<Pixmap, String> {
        let (w, h) = match self.sizes.get(path) {
            Some(s) => *s,
            None => {
                let info = probe(path)?;
                if info.width == 0 || info.width as u64 * info.height as u64 > MAX_PIXELS {
                    return Err("no usable picture in this video".into());
                }
                self.sizes.insert(path.to_path_buf(), (info.width, info.height));
                (info.width, info.height)
            }
        };
        let size = (scaled(w, density), scaled(h, density));
        self.frame(layer, path, want, fps, size, backwards)
    }

    /// The cut-out that goes with a picture or a frame of this size.
    #[allow(clippy::too_many_arguments)]
    pub fn cutout(
        &mut self,
        layer: u64,
        what: Find,
        path: &Path,
        want: Option<u64>,
        fps: u32,
        size: (u32, u32),
        backwards: bool,
    ) -> Result<Pixmap, String> {
        let Some(want) = want else {
            let small = open(path).map_err(|e| format!("{}: {e}", path.display()))?.to_luma8();
            let full = image::imageops::resize(&small, size.0, size.1, image::imageops::FilterType::Triangle);
            return premultiply(full.iter().flat_map(|v| [*v, *v, *v, 255]).collect(), size.0, size.1);
        };
        if !path.is_file() {
            return Err(format!("file not found: {}", path.display()));
        }
        let mark = if what == Find::People { CUTOUT } else { SKIN };
        self.frame(layer | mark, path, want, fps, size, backwards)
    }

    fn frame(
        &mut self,
        layer: u64,
        path: &Path,
        want: u64,
        fps: u32,
        size: (u32, u32),
        backwards: bool,
    ) -> Result<Pixmap, String> {
        let file = (path.to_path_buf(), fps);
        if let Some(end) = self.ends.get(&file) {
            return self.decode(layer, path, want.min(*end), fps, size, backwards);
        }
        match self.decode(layer, path, want, fps, size, backwards) {
            Err(e) if e == NO_FRAME => {
                // The clip starts after the end of its file, where the last frame stays.
                let end = last_frame(path, want, fps, size)?;
                self.ends.insert(file, end);
                self.decode(layer, path, want.min(end), fps, size, backwards)
            }
            other => {
                let last = self.videos.get(&layer).filter(|_| !backwards).and_then(|d| d.last.as_ref()).map(|l| l.0);
                if let Some(end) = last.filter(|l| other.is_ok() && *l < want) {
                    self.ends.insert(file, end);
                }
                other
            }
        }
    }

    fn decode(
        &mut self,
        layer: u64,
        path: &Path,
        want: u64,
        fps: u32,
        size: (u32, u32),
        backwards: bool,
    ) -> Result<Pixmap, String> {
        // Small ones are decoded in less time than the card takes to hand them over.
        let large = self.sizes.get(path).is_some_and(|s| s.0 as u64 * s.1 as u64 >= 3_000_000);
        let card = large && ON_CARD.load(Ordering::Relaxed);
        if backwards {
            let of = (path.to_path_buf(), fps, size);
            let ready = self
                .batches
                .get(&layer)
                .is_some_and(|(o, first, frames)| *o == of && want >= *first && want < first + frames.len() as u64);
            if !ready {
                let first = want.saturating_sub(BACKWARDS - 1);
                let mut decoder = Decoder::start(path, fps, first, size, card)?;
                let frames = (first..=want).map(|n| decoder.read(n)).collect::<Result<Vec<_>, _>>()?;
                self.batches.insert(layer, (of, first, frames));
            }
            let (_, first, frames) = self.batches.get(&layer).ok_or("no frames")?;
            return Ok(frames[(want - first) as usize].clone());
        }
        let reuse = self.videos.get(&layer).is_some_and(|d| {
            d.path == path
                && d.fps == fps
                && d.size == size
                && (d.last.as_ref().is_some_and(|l| l.0 == want) || (want >= d.next && want < d.next + fps as u64 * 2))
        });
        if !reuse {
            // ffmpeg gives nothing when it starts on the very last frame.
            let end = self.ends.get(&(path.to_path_buf(), fps)).map_or(u64::MAX, |e| e.saturating_sub(fps as u64 / 2));
            let from = want.min(end);
            let mut decoder = Decoder::start(path, fps, from, size, card)?;
            if card && decoder.read(from).is_err() {
                // The card may be the reason.
                decoder = Decoder::start(path, fps, from, size, false)?;
            }
            self.videos.insert(layer, decoder);
        }
        self.videos.get_mut(&layer).ok_or("no decoder")?.read(want)
    }
}

/// A small picture of a file, `seconds` into it, for the library and the timeline.
pub fn thumbnail(path: &Path, seconds: f32, height: u32) -> Result<Pixmap, String> {
    let kind = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    if IMAGES.contains(&kind.as_str()) {
        return small(&open(path)?, height);
    }
    let info = probe(path)?;
    if info.width == 0 {
        return Err("no picture in this file".into());
    }
    let size = (scaled(info.width, height as f32 / info.height.max(1) as f32), height);
    let first = frame_number(seconds, 10);
    Decoder::start(path, 10, first, size, false)?.read(first)
}

fn small(picture: &image::DynamicImage, height: u32) -> Result<Pixmap, String> {
    let small = picture.thumbnail(height * 4, height).to_rgba8();
    let (w, h) = small.dimensions();
    premultiply(small.into_raw(), w, h)
}

/// The same of a picture file in memory.
pub fn thumbnail_of(data: &[u8], height: u32) -> Result<Pixmap, String> {
    small(&image::load_from_memory(data).map_err(|e| e.to_string())?, height)
}

/// File types that the app opens.
pub const IMAGES: [&str; 8] = ["png", "jpg", "jpeg", "webp", "gif", "bmp", "svg", "svgz"];

/// Any picture that can be used, also an SVG.
pub fn open(path: &Path) -> Result<image::DynamicImage, String> {
    if !vector::is_one(path) {
        return image::open(path).map_err(|e| e.to_string());
    }
    let pix = vector::draw(path, 2.0)?;
    let (w, h) = (pix.width(), pix.height());
    let plain = |p: &tiny_skia::PremultipliedColorU8| {
        let c = p.demultiply();
        [c.red(), c.green(), c.blue(), c.alpha()]
    };
    let data = pix.pixels().iter().flat_map(plain).collect();
    let made = image::RgbaImage::from_raw(w, h, data).ok_or("no usable picture")?;
    Ok(image::DynamicImage::ImageRgba8(made))
}

/// Width and height of a picture.
pub fn dimensions(path: &Path) -> Result<(u32, u32), String> {
    if vector::is_one(path) {
        return vector::size(path);
    }
    image::image_dimensions(path).map_err(|e| e.to_string())
}
pub const VIDEOS: [&str; 6] = ["mp4", "mov", "mkv", "webm", "avi", "m4v"];
pub const SOUNDS: [&str; 6] = ["mp3", "wav", "ogg", "m4a", "flac", "aac"];
