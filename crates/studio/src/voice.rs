//! Turns written text into speech on the timeline. The voice model is downloaded once and runs on this computer.
use crate::{current, fetch::fetch, files, speech};
use std::path::{Path, PathBuf};
use studio_core::{Caption, Command, Content, LayerSpec, Project};
use studio_render::voice::{self, Part};

struct File {
    name: &'static str,
    bytes: u64,
    sha256: &'static str,
}

const FROM: &str = "https://huggingface.co/Supertone/supertonic-3/resolve/3cadd1ee6394adea1bd021217a0e650ede09a323";

/// In the order of `studio_render::voice::FILES`.
const MODEL: [File; 5] = [
    File {
        name: "duration_predictor.onnx",
        bytes: 3700147,
        sha256: "c3eb91414d5ff8a7a239b7fe9e34e7e2bf8a8140d8375ffb14718b1c639325db",
    },
    File {
        name: "text_encoder.onnx",
        bytes: 36416150,
        sha256: "c7befd5ea8c3119769e8a6c1486c4edc6a3bc8365c67621c881bbb774b9902ff",
    },
    File {
        name: "vector_estimator.onnx",
        bytes: 256534781,
        sha256: "883ac868ea0275ef0e991524dc64f16b3c0376efd7c320af6b53f5b780d7c61c",
    },
    File {
        name: "vocoder.onnx",
        bytes: 101424195,
        sha256: "085de76dd8e8d5836d6ca66826601f615939218f90e519f70ee8a36ed2a4c4ba",
    },
    File {
        name: "unicode_indexer.json",
        bytes: 277676,
        sha256: "9bf7346e43883a81f8645c81224f786d43c5b57f3641f6e7671a7d6c493cb24f",
    },
];

/// Men and women in turn.
const VOICES: [File; 10] = [
    File { name: "M1.json", bytes: 291748, sha256: "e35604687f5d23694b8e91593a93eec0e4eca6c0b02bb8ed69139ab2ea6b0a5b" },
    File { name: "F1.json", bytes: 292046, sha256: "bbdec6ee00231c2c742ad05483df5334cab3b52fda3ba38e6a07059c4563dbc2" },
    File { name: "M2.json", bytes: 292055, sha256: "b76cbf62bac707c710cf0ae5aba5e31eea1a6339a9734bfae33ab98499534a50" },
    File { name: "F2.json", bytes: 292423, sha256: "7c722c6a72707b1a77f035d67f0d1351ba187738e06f7683e8c72b1df3477fc6" },
    File { name: "M3.json", bytes: 290198, sha256: "ea1ac35ccb91b0d7ecad533a2fbd0eec10c91513d8951e3b25fbba99954e159b" },
    File { name: "F3.json", bytes: 290794, sha256: "12f6ef2573baa2defa1128069cb59f203e3ab67c92af77b42df8a0e3a2f7c6ab" },
    File { name: "M4.json", bytes: 291522, sha256: "ca8eefad4fcd989c9379032ff3e50738adc547eeb5e221b82593a6d7b3bac303" },
    File { name: "F4.json", bytes: 291808, sha256: "c2fa764c1225a76dfc3e2c73e8aa4f70d9ee48793860eb34c295fff01c2e032b" },
    File { name: "M5.json", bytes: 291469, sha256: "dd22b92740314321f8ae11c5e87f8dd60d060f15dd3a632b5adf77f471f77af2" },
    File { name: "F5.json", bytes: 291479, sha256: "45966e73316415626cf41a7d1c6f3b4c70dbc1ba2bee5c1978ef0ce33244fc8d" },
];

/// The names by which voices are chosen.
pub const NAMES: [&str; 10] = ["M1", "F1", "M2", "F2", "M3", "F3", "M4", "F4", "M5", "F5"];

pub const LANGUAGES: [(&str, &str); 14] = [
    ("ar", "العربية"),
    ("en", "English"),
    ("fr", "Français"),
    ("es", "Español"),
    ("de", "Deutsch"),
    ("it", "Italiano"),
    ("pt", "Português"),
    ("tr", "Türkçe"),
    ("hi", "हिन्दी"),
    ("id", "Indonesia"),
    ("ru", "Русский"),
    ("vi", "Tiếng Việt"),
    ("ja", "日本語"),
    ("ko", "한국어"),
];

/// Most letters of one text.
pub const MOST: usize = 5000;

pub struct Wish {
    pub text: String,
    /// A code from `LANGUAGES`.
    pub language: String,
    /// One of `NAMES`.
    pub voice: String,
    /// 1 is usual, 0.7 to 1.5.
    pub speed: f32,
}

/// Finished speech.
pub struct Spoken {
    path: PathBuf,
    parts: Vec<Part>,
    /// The page that was open when it was begun.
    pub page: u64,
}

fn folder() -> PathBuf {
    current::home().join("models").join("supertonic-3")
}

fn here(f: &File) -> bool {
    std::fs::metadata(folder().join(f.name)).is_ok_and(|m| m.len() == f.bytes)
}

/// The files still to be downloaded for a voice.
fn missing(voice: &str) -> Vec<(&'static File, &'static str)> {
    let voices = VOICES.iter().zip(NAMES).filter(|(_, name)| *name == voice).map(|(f, _)| (f, "voice_styles"));
    MODEL.iter().map(|f| (f, "onnx")).chain(voices).filter(|(f, _)| !here(f)).collect()
}

/// Megabytes to download before this voice can speak; 0 when there is nothing worth telling of.
pub fn to_download(voice: &str) -> u64 {
    missing(voice).iter().map(|(f, _)| f.bytes).sum::<u64>() / 1_000_000
}

/// The language a text is most likely in, as far as its letters tell.
pub fn guess(text: &str) -> &'static str {
    let arabic = text.chars().filter(|c| matches!(c, '\u{600}'..='\u{6ff}')).count();
    if arabic * 2 > text.chars().filter(|c| c.is_alphabetic()).count() {
        "ar"
    } else {
        "en"
    }
}

/// Speaks the text into a new file beside the project, after downloading what is missing.
/// `tell` gets the part done, 0 to 1, and stops the work by returning false.
pub fn speak(p: &Project, base: &Path, wish: &Wish, tell: &mut dyn FnMut(f32) -> bool) -> Result<Spoken, String> {
    if !NAMES.contains(&wish.voice.as_str()) {
        return Err(format!("the voice is one of {}", NAMES.join(", ")));
    }
    if !LANGUAGES.iter().any(|(code, _)| *code == wish.language) {
        return Err(format!("the language is one of {}", LANGUAGES.map(|l| l.0).join(", ")));
    }
    if wish.text.chars().count() > MOST {
        return Err("the text is too long to say at once".into());
    }
    let missing = missing(&wish.voice);
    let all: u64 = missing.iter().map(|(f, _)| f.bytes).sum();
    let share = if all > 1_000_000 { 0.9 } else { 0.0 };
    let mut done = 0;
    for (f, place) in missing {
        let url = format!("{FROM}/{place}/{}", f.name);
        fetch(&url, &folder().join(f.name), (f.bytes, f.sha256), &mut |part| {
            tell(share * (done as f32 + part * f.bytes as f32) / all as f32)
        })?;
        done += f.bytes;
    }
    let out = base.join("edited");
    let path = (1..).map(|n| out.join(format!("voice {n}.wav"))).find(|p| !p.exists()).ok_or("no free name")?;
    let ask = (wish.text.as_str(), wish.language.as_str(), wish.speed.clamp(0.7, 1.5));
    let parts = voice::speak(&folder(), &folder().join(format!("{}.json", wish.voice)), ask, &path, &mut |part| {
        tell(share + (1.0 - share) * part)
    })?;
    Ok(Spoken { path, parts, page: p.page })
}

impl Spoken {
    /// Puts it on the open page at `start` seconds, with its words as subtitles if wished.
    pub fn commands(&self, p: &Project, base: &Path, start: f32, subtitles: bool) -> Vec<Command> {
        let end = start + self.parts.last().map_or(0.1, |p| p.end);
        let path = self.path.strip_prefix(base).unwrap_or(&self.path).to_string_lossy().into_owned();
        let name = self.parts.first().map(|p| p.text.chars().take(30).collect::<String>());
        let content = Content::Audio { path: path.clone(), offset: 0.0, volume: 1.0 };
        let layer = LayerSpec { content, name, start: Some(start), end: Some(end), ..LayerSpec::default() };
        let mut out = vec![Command::AddMedia { paths: vec![path] }];
        if end > p.duration {
            out.push(files::duration(end));
        }
        if subtitles {
            let heard = self.parts.iter().flat_map(sentences);
            let heard = heard.map(|c| Caption { start: c.start + start, end: c.end + start, ..c }).collect();
            let captions = speech::lines(heard, speech::widest(p), end);
            out.extend(captions.chunks(400).map(|c| Command::AddCaptions {
                captions: c.to_vec(),
                size: None,
                color: None,
            }));
        }
        out.push(Command::AddLayer { layer });
        out
    }
}

/// The sentences of a part, which share its time by their length.
fn sentences(part: &Part) -> Vec<Caption> {
    let pieces = part.text.split_inclusive(['.', '!', '?', '؟']).filter(|s| s.chars().any(char::is_alphanumeric));
    let pieces: Vec<&str> = pieces.collect();
    let count = |s: &str| s.chars().count() as f32;
    let all: f32 = pieces.iter().map(|s| count(s)).sum();
    let mut at = part.start;
    pieces
        .into_iter()
        .map(|s| {
            let start = at;
            at += (part.end - part.start) * count(s) / all;
            Caption { start, end: at, text: s.trim().into() }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_match_what_the_model_needs() {
        assert_eq!(MODEL.map(|f| f.name), voice::FILES);
        assert!(VOICES.iter().zip(NAMES).all(|(f, name)| f.name == format!("{name}.json")));
        assert!(MODEL.iter().chain(&VOICES).all(|f| f.sha256.len() == 64 && f.bytes > 0));
        assert_eq!((guess("مرحبا بكم ABC"), guess("Hello")), ("ar", "en"));
    }

    #[test]
    fn speech_is_put_on_the_timeline_with_its_words() {
        let part = |text: &str, start, end| Part { text: text.into(), start, end };
        let spoken = Spoken {
            path: "/p/edited/voice 1.wav".into(),
            parts: vec![part("مرحبا بكم. كيف الحال؟", 0.0, 4.0), part("وداعا", 4.3, 6.0)],
            page: 0,
        };
        let mut p = Project { duration: 5.0, ..Project::default() };
        for c in spoken.commands(&p.clone(), Path::new("/p"), 2.0, true) {
            studio_core::apply(&mut p, c).unwrap();
        }
        assert_eq!(p.duration, 8.0);
        let sound = p.layers.iter().find(|l| l.is_media()).unwrap();
        assert_eq!((sound.start, sound.end), (2.0, 8.0));
        let words: Vec<_> = p.layers.iter().filter(|l| !l.is_media()).map(|l| (l.start, l.end)).collect();
        assert_eq!(words.len(), 3);
        assert!(words[0].0 == 2.0 && (words[1].1 - 6.0).abs() < 0.01 && (words[2].0 - 6.3).abs() < 0.01);
    }
}
