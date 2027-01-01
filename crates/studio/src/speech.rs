//! Writes down what is said in a project. Everything stays on this computer: a Whisper model
//! is downloaded once, and whisper.cpp runs it.
use crate::current;
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;
use std::time::Duration;
use studio_core::{Caption, Content, Project, Store};
use studio_render::audio;
use whisper_rs::{FullParams, SamplingStrategy, WhisperContext, WhisperContextParameters};

pub struct Model {
    /// Its name in the settings and, with `ggml-` and `.bin`, its file.
    pub name: &'static str,
    pub bytes: u64,
    sha256: &'static str,
}

/// From the quickest to the most accurate.
pub const MODELS: [Model; 3] = [
    Model { name: "base-q5_1", bytes: 0, sha256: "" },
    Model { name: "small-q5_1", bytes: 0, sha256: "" },
    Model { name: "large-v3-turbo-q5_0", bytes: 0, sha256: "" },
];
pub const USUAL: usize = 1;

/// Whether automatic subtitles are offered. They wait until the models' sizes and sums are known.
pub const OFFERED: bool = MODELS[USUAL].bytes > 0;

pub const LANGUAGES: [(&str, &str); 12] = [
    ("auto", ""),
    ("ar", "العربية"),
    ("en", "English"),
    ("fr", "Français"),
    ("es", "Español"),
    ("de", "Deutsch"),
    ("tr", "Türkçe"),
    ("ur", "اردو"),
    ("fa", "فارسی"),
    ("hi", "हिन्दी"),
    ("id", "Indonesia"),
    ("ru", "Русский"),
];

impl Model {
    fn path(&self) -> PathBuf {
        current::home().join("models").join(format!("ggml-{}.bin", self.name))
    }

    pub fn ready(&self) -> bool {
        std::fs::metadata(self.path()).is_ok_and(|m| m.len() == self.bytes)
    }

    /// Fetches the model, going on from where an earlier try stopped. `tell` gets the part done,
    /// 0 to 1, and stops the download by returning false.
    pub fn download(&self, tell: &mut dyn FnMut(f32) -> bool) -> Result<(), String> {
        let url = format!("https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-{}.bin", self.name);
        self.download_from(&url, &self.path(), tell)
    }

    fn download_from(&self, url: &str, path: &Path, tell: &mut dyn FnMut(f32) -> bool) -> Result<(), String> {
        let offline = |e: reqwest::Error| format!("download failed: {e}");
        let part = path.with_extension("part");
        std::fs::create_dir_all(path.parent().ok_or("no folder")?).map_err(|e| e.to_string())?;
        let mut file = std::fs::OpenOptions::new().create(true).append(true).open(&part).map_err(|e| e.to_string())?;
        let mut have = file.metadata().map_err(|e| e.to_string())?.len();
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().map_err(|e| e.to_string())?;
        if have < self.bytes {
            runtime.block_on(async {
                let client = reqwest::Client::builder()
                    .connect_timeout(Duration::from_secs(20))
                    .read_timeout(Duration::from_secs(60))
                    .build()
                    .map_err(offline)?;
                let request = client.get(url).header("Range", format!("bytes={have}-"));
                let mut reply = request.send().await.and_then(|r| r.error_for_status()).map_err(offline)?;
                if reply.status() != reqwest::StatusCode::PARTIAL_CONTENT && have > 0 {
                    file.set_len(0).map_err(|e| e.to_string())?;
                    have = 0;
                }
                while let Some(piece) = reply.chunk().await.map_err(offline)? {
                    file.write_all(&piece).map_err(|e| e.to_string())?;
                    have += piece.len() as u64;
                    if have > self.bytes || !tell(have as f32 / self.bytes as f32) {
                        break;
                    }
                }
                Ok::<(), String>(())
            })?;
        }
        drop(file);
        if have < self.bytes {
            return Err("cancelled".into());
        }
        // Checked as a whole, so that a damaged or exchanged file is never used.
        let mut sum = Sha256::new();
        let mut file = std::fs::File::open(&part).map_err(|e| e.to_string())?;
        let mut piece = vec![0; 1 << 20];
        loop {
            match file.read(&mut piece).map_err(|e| e.to_string())? {
                0 => break,
                n => sum.update(&piece[..n]),
            }
        }
        drop(file);
        let sum: String = sum.finalize().iter().map(|b| format!("{b:02x}")).collect();
        if sum != self.sha256 {
            let _ = std::fs::remove_file(&part);
            return Err("the speech model arrived damaged".into());
        }
        std::fs::rename(&part, path).map_err(|e| e.to_string())
    }
}

/// The best model that is already here.
pub fn best() -> Option<&'static Model> {
    MODELS.iter().rev().find(|m| m.ready())
}

/// The sound to listen to as 16 kHz mono, and the project second it starts at:
/// one layer, or everything but the music that goes down under speech.
fn sound(p: &Project, store: &Store, layer: Option<u64>) -> Result<(Vec<f32>, f32), String> {
    const RATE: u32 = 16000;
    let mut p = p.clone();
    let mut from = 0.0;
    if let Some(id) = layer {
        p.layers.retain(|l| l.id == id);
        let l = p.layers.first_mut().ok_or_else(|| format!("no layer {id}"))?;
        (l.duck, l.muted, l.visible) = (0.0, false, true);
        if let Content::Video { volume, .. } | Content::Audio { volume, .. } = &mut l.content {
            *volume = 1.0;
        }
        from = l.start;
        p.duration = p.duration.min(l.end);
    } else {
        p.layers.retain(|l| l.duck <= 0.0);
    }
    let mut command = audio::playback(&p, store.dir(), from, RATE)?.ok_or("there is no sound to listen to")?;
    let out = command.stdin(Stdio::null()).output().map_err(|e| e.to_string())?;
    let samples: Vec<f32> = out
        .stdout
        .chunks_exact(4)
        .map(|b| (i16::from_le_bytes([b[0], b[1]]) as f32 + i16::from_le_bytes([b[2], b[3]]) as f32) / 65536.0)
        .collect();
    if samples.iter().all(|s| s.abs() < 0.003) {
        return Err("there is no sound to listen to".into());
    }
    Ok((samples, from))
}

pub struct Wish {
    /// One layer, or all of them.
    pub layer: Option<u64>,
    /// A code from `LANGUAGES`.
    pub language: String,
    /// Writes English whatever is spoken.
    pub to_english: bool,
}

/// Turns speech into captions in project time, until `stop` is set. `tell` gets the part done, 0 to 1.
pub fn captions(
    model: &Model,
    p: &Project,
    store: &Store,
    wish: &Wish,
    stop: &AtomicBool,
    mut tell: impl FnMut(f32) + 'static,
) -> Result<Vec<Caption>, String> {
    #[cfg(target_arch = "x86_64")]
    if !["avx2", "fma", "f16c", "bmi2"].iter().zip(features()).all(|(_, on)| on) {
        return Err("this processor is too old for speech recognition".into());
    }
    if !LANGUAGES.iter().any(|(code, _)| *code == wish.language) {
        return Err(format!("the language is one of {}", LANGUAGES.map(|l| l.0).join(", ")));
    }
    let (sound, from) = sound(p, store, wish.layer)?;
    static QUIET: OnceLock<()> = OnceLock::new();
    QUIET.get_or_init(whisper_rs::install_logging_hooks);
    let text = |e: whisper_rs::WhisperError| format!("speech recognition: {e}");
    let context = WhisperContext::new_with_params(model.path(), WhisperContextParameters::default()).map_err(text)?;
    let mut state = context.create_state().map_err(text)?;
    let mut params = FullParams::new(SamplingStrategy::BeamSearch { beam_size: 5, patience: -1.0 });
    let cores = std::thread::available_parallelism().map_or(4, |n| n.get());
    params.set_n_threads((cores * 3 / 4).clamp(1, 8) as i32);
    params.set_language(Some(&wish.language));
    params.set_translate(wish.to_english);
    params.set_print_progress(false);
    params.set_print_realtime(false);
    params.set_print_timestamps(false);
    params.set_suppress_nst(true);
    // A mistake in one part is not carried into the next.
    params.set_no_context(true);
    params.set_progress_callback_safe(move |percent: i32| tell(percent as f32 / 100.0));
    unsafe extern "C" fn stopped(stop: *mut std::ffi::c_void) -> bool {
        (*(stop as *const AtomicBool)).load(Ordering::Relaxed)
    }
    // SAFETY: `stop` is borrowed for longer than `state.full` runs, the only place that calls this.
    // The library's own safe version passes its closure with the wrong type.
    unsafe {
        params.set_abort_callback(Some(stopped));
        params.set_abort_callback_user_data(stop as *const AtomicBool as *mut std::ffi::c_void);
    }
    let result = state.full(params, &sound);
    if stop.load(Ordering::Relaxed) {
        return Err("cancelled".into());
    }
    result.map_err(text)?;
    let heard = state.as_iter().filter(|s| s.no_speech_probability() < 0.8).filter_map(|s| {
        let text = s.to_str_lossy().ok()?.trim().to_string();
        let time = |t: i64| from + t as f32 / 100.0;
        Some(Caption { start: time(s.start_timestamp()), end: time(s.end_timestamp()), text })
    });
    let size = p.width.min(p.height) as f32 * 0.06;
    // A letter is about half as wide as it is tall.
    let most = (p.width as f32 * 0.85 / (size * 0.5)).clamp(12.0, 42.0) as usize;
    let lines = lines(heard.collect(), most, p.duration);
    if lines.is_empty() {
        return Err("no speech was heard".into());
    }
    Ok(lines)
}

#[cfg(target_arch = "x86_64")]
fn features() -> [bool; 4] {
    [
        is_x86_feature_detected!("avx2"),
        is_x86_feature_detected!("fma"),
        is_x86_feature_detected!("f16c"),
        is_x86_feature_detected!("bmi2"),
    ]
}

/// Cuts long sentences into lines of at most about `most` letters, and drops what is not speech.
fn lines(heard: Vec<Caption>, most: usize, end: f32) -> Vec<Caption> {
    let mut out: Vec<Caption> = Vec::new();
    let mut repeats = 0;
    let mut before = String::new();
    for c in heard {
        // Sounds are written as [Music], (applause) or ♪.
        let spoken = !c.text.starts_with(['[', '(', '♪', '*']) && c.text.chars().any(char::is_alphanumeric);
        // In noise the model can get stuck on one sentence.
        repeats = if c.text == before { repeats + 1 } else { 0 };
        before.clone_from(&c.text);
        if !spoken || repeats > 1 || c.start >= end || c.end <= c.start {
            continue;
        }
        let letters = c.text.chars().count();
        let mut rows = vec![String::new(); letters.div_ceil(most)];
        let mut passed = 0;
        for word in c.text.split_whitespace() {
            // The rows share the sentence evenly, and a word goes where its middle falls.
            let long = word.chars().count();
            let row = ((passed + long / 2) * rows.len() / letters).min(rows.len() - 1);
            passed += long + 1;
            if !rows[row].is_empty() {
                rows[row].push(' ');
            }
            rows[row] += word;
        }
        rows.retain(|r| !r.is_empty());
        let all: usize = rows.iter().map(|r| r.chars().count()).sum();
        let (mut at, stop) = (c.start, c.end.min(end));
        for text in rows {
            let next = at + (stop - at.min(stop)).min((stop - c.start) * text.chars().count() as f32 / all as f32);
            if next - at > 0.05 {
                // One line leaves before the next one comes.
                if let Some(last) = out.last_mut().filter(|l| l.end > at && l.start < at) {
                    last.end = at;
                }
                out.push(Caption { start: at, end: next, text });
            }
            at = next;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn caption(start: f32, end: f32, text: &str) -> Caption {
        Caption { start, end, text: text.into() }
    }

    #[test]
    fn a_download_goes_on_where_it_stopped_and_is_checked() {
        let data: Vec<u8> = (0..3_000_000u32).map(|i| (i * 7 % 251) as u8).collect();
        let sum: String = Sha256::digest(&data).iter().map(|b| format!("{b:02x}")).collect();
        let model = Model { name: "test", bytes: data.len() as u64, sha256: sum.leak() };
        let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
        let url = format!("http://{}/model", server.server_addr().to_ip().unwrap());
        let sent = data.clone();
        std::thread::spawn(move || {
            for request in server.incoming_requests() {
                let range = request.headers().iter().find(|h| h.field.equiv("Range")).unwrap().value.to_string();
                let from: usize = range.trim_start_matches("bytes=").trim_end_matches('-').parse().unwrap();
                let status = if from > 0 { 206 } else { 200 };
                let _ = request.respond(tiny_http::Response::from_data(&sent[from..]).with_status_code(status));
            }
        });
        let dir = std::env::temp_dir().join(format!("studio-model-{}", std::process::id()));
        let path = dir.join("model.bin");
        assert_eq!(model.download_from(&url, &path, &mut |_| false).unwrap_err(), "cancelled");
        let have = std::fs::metadata(path.with_extension("part")).unwrap().len();
        assert!(have > 0 && have < model.bytes && !path.exists());
        let mut first = None;
        model
            .download_from(&url, &path, &mut |p| {
                first.get_or_insert(p);
                true
            })
            .unwrap();
        assert!(first.unwrap() > have as f32 / model.bytes as f32, "it started again");
        assert_eq!(std::fs::read(&path).unwrap(), data);

        let other = Model { name: "test", bytes: model.bytes, sha256: "0" };
        let path = dir.join("other.bin");
        assert!(other.download_from(&url, &path, &mut |_| true).unwrap_err().contains("damaged"));
        assert!(!path.exists() && !path.with_extension("part").exists());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn long_sentences_become_short_lines_on_time() {
        let long = "مرحبا بكم في قناتي اليوم سنتحدث عن رحلة جميلة إلى الجبال";
        let heard = vec![
            caption(0.0, 4.0, long),
            caption(4.0, 5.0, "[Music]"),
            caption(5.0, 6.0, "شكرا"),
            caption(6.0, 7.0, "شكرا"),
            caption(7.0, 8.0, "شكرا"),
            caption(9.5, 12.0, "نهاية"),
        ];
        let lines = lines(heard, 30, 10.0);
        let words: Vec<_> = lines.iter().map(|l| l.text.as_str()).collect();
        assert_eq!(words[..2].join(" "), long);
        assert!(words[..2].iter().all(|w| w.chars().count() <= 32), "{words:?}");
        assert_eq!(words[2..], ["شكرا", "شكرا", "نهاية"]);
        assert!((lines[1].end - 4.0).abs() < 0.01 && lines[1].start == lines[0].end);
        assert_eq!(lines.last().unwrap().end, 10.0);
    }
}
