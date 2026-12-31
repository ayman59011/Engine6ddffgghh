//! Pictures are decoded in Rust. Video and sound go through the ffmpeg program.
use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdout, Command, Stdio};
use std::time::SystemTime;
use tiny_skia::{IntSize, Pixmap};

const MAX_PIXELS: u64 = 4096 * 4096;

/// The `ffmpeg` or `ffprobe` beside this program if there is one, else on PATH.
pub fn tool(name: &str) -> Command {
    let file = format!("{name}{}", std::env::consts::EXE_SUFFIX);
    let beside = std::env::current_exe().ok().and_then(|e| Some(e.parent()?.join(&file))).filter(|p| p.is_file());
    #[allow(unused_mut)]
    let mut command = Command::new(beside.unwrap_or_else(|| file.into()));
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut command, 0x0800_0000); // no console window
    command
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
}

pub fn probe(path: &Path) -> Result<Info, String> {
    if !path.is_file() {
        return Err(format!("file not found: {}", path.display()));
    }
    let out = tool("ffprobe")
        .args(["-v", "error", "-protocol_whitelist", "file,pipe", "-show_streams", "-of", "json"])
        .arg(input(path))
        .output()
        .map_err(|e| format!("video and audio need ffmpeg installed ({e})"))?;
    let json: serde_json::Value = serde_json::from_slice(&out.stdout).map_err(|e| e.to_string())?;
    let streams = json["streams"].as_array().ok_or("not a media file")?;
    let mut info = Info { width: 0, height: 0, has_audio: false };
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

/// Reads one video's frames in order, restarting only to jump.
struct Decoder {
    path: PathBuf,
    fps: u32,
    child: Child,
    out: ChildStdout,
    size: (u32, u32),
    /// Frame number that `out` yields next.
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
    fn start(path: &Path, fps: u32, frame: u64, size: (u32, u32)) -> Result<Self, String> {
        let mut child = tool("ffmpeg")
            .args(["-v", "quiet", "-nostdin", "-protocol_whitelist", "file,pipe", "-ss"])
            .arg(format!("{:.4}", frame as f64 / fps as f64))
            .arg("-i")
            .arg(input(path))
            .args(["-an", "-vf", &format!("fps={fps},scale={}:{}", size.0, size.1)])
            .args(["-f", "rawvideo", "-pix_fmt", "rgba", "pipe:1"])
            .stdout(Stdio::piped())
            .spawn()
            .map_err(|e| format!("video needs ffmpeg installed ({e})"))?;
        let out = child.stdout.take().ok_or("no video output")?;
        Ok(Self { path: path.to_path_buf(), fps, child, out, size, next: frame, last: None })
    }

    /// The frame numbered `want`, or the last one if the video is shorter.
    fn read(&mut self, want: u64) -> Result<Pixmap, String> {
        while self.next <= want {
            let mut data = vec![0; self.size.0 as usize * self.size.1 as usize * 4];
            if self.out.read_exact(&mut data).is_err() {
                break;
            }
            if self.next == want || self.last.is_none() || self.next + 2 > want {
                self.last = Some((self.next, premultiply(data, self.size.0, self.size.1)?));
            }
            self.next += 1;
        }
        self.last.as_ref().map(|(_, p)| p.clone()).ok_or_else(|| "the video has no frame here".into())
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

#[derive(Default)]
pub struct Media {
    images: HashMap<PathBuf, (Option<SystemTime>, Pixmap)>,
    sizes: HashMap<PathBuf, (u32, u32)>,
    videos: HashMap<u64, Decoder>,
}

impl Media {
    pub fn image(&mut self, path: &Path) -> Result<Pixmap, String> {
        let changed =
            std::fs::metadata(path).map_err(|_| format!("file not found: {}", path.display()))?.modified().ok();
        if let Some((when, pix)) = self.images.get(path) {
            if *when == changed {
                return Ok(pix.clone());
            }
        }
        let (w, h) = image::image_dimensions(path).map_err(|e| e.to_string())?;
        if w as u64 * h as u64 > MAX_PIXELS {
            return Err("the picture is larger than 4096 x 4096 pixels".into());
        }
        let pix = premultiply(image::open(path).map_err(|e| e.to_string())?.to_rgba8().into_raw(), w, h)?;
        self.images.insert(path.to_path_buf(), (changed, pix.clone()));
        Ok(pix)
    }

    pub fn video(&mut self, layer: u64, path: &Path, seconds: f32, fps: u32) -> Result<Pixmap, String> {
        let want = (seconds as f64 * fps as f64 + 1e-3).floor() as u64;
        let size = match self.sizes.get(path) {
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
        let reuse = self.videos.get(&layer).is_some_and(|d| {
            d.path == path
                && d.fps == fps
                && (d.last.as_ref().is_some_and(|l| l.0 == want) || (want >= d.next && want < d.next + fps as u64 * 2))
        });
        if !reuse {
            self.videos.insert(layer, Decoder::start(path, fps, want, size)?);
        }
        self.videos.get_mut(&layer).ok_or("no decoder")?.read(want)
    }
}
