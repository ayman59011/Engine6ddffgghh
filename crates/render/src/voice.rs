//! Reads text aloud with Supertonic 3 (Supertone, OpenRAIL-M), on this computer.
use crate::numbers;
use rten::{Model, ValueOrView};
use rten_tensor::prelude::*;
use rten_tensor::NdTensor;
use serde_json::Value;
use std::path::Path;
use unicode_normalization::UnicodeNormalization;

/// Samples in a second of what is made.
pub const RATE: u32 = 44100;
/// Samples that one step of the sound's short form stands for.
const STEP: usize = 512 * 6;
/// Values of the short form at each step.
const DEEP: usize = 24 * 6;
/// More rounds sound cleaner and take longer.
const ROUNDS: usize = 8;
/// Most letters read in one go.
const MOST: usize = 280;
/// Silence between two parts, in seconds.
const PAUSE: f32 = 0.3;

/// The files of the model, in its folder.
pub const FILES: [&str; 5] =
    ["duration_predictor.onnx", "text_encoder.onnx", "vector_estimator.onnx", "vocoder.onnx", "unicode_indexer.json"];

/// One part of a text as it is spoken, in seconds.
#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    pub text: String,
    pub start: f32,
    pub end: f32,
}

struct Speaker {
    length: Model,
    text: Model,
    sound: Model,
    last: Model,
    letters: Vec<i32>,
    tone: NdTensor<f32, 3>,
    pace: NdTensor<f32, 3>,
}

fn read(path: &Path) -> Result<Value, String> {
    let data = std::fs::read(path).map_err(|e| e.to_string())?;
    serde_json::from_slice(&data).map_err(|e| e.to_string())
}

/// A table of numbers in a voice file.
fn table(voice: &Value, name: &str, shape: [usize; 3]) -> Result<NdTensor<f32, 3>, String> {
    fn add(v: &Value, to: &mut Vec<f32>) {
        match v {
            Value::Array(list) => list.iter().for_each(|v| add(v, to)),
            v => to.extend(v.as_f64().map(|v| v as f32)),
        }
    }
    let mut data = Vec::new();
    add(&voice[name]["data"], &mut data);
    if data.len() != shape.iter().product::<usize>() {
        return Err("the voice file is damaged".into());
    }
    Ok(NdTensor::from_data(shape, data))
}

fn run<const N: usize>(model: &Model, inputs: Vec<(&str, ValueOrView)>) -> Result<NdTensor<f32, N>, String> {
    let text = |e: &dyn std::fmt::Display| format!("the voice model: {e}");
    let inputs: Result<Vec<_>, _> = inputs.into_iter().map(|(name, v)| model.node_id(name).map(|id| (id, v))).collect();
    let out = *model.output_ids().first().ok_or("the voice model has no answer")?;
    let mut all = model.run(inputs.map_err(|e| text(&e))?, &[out], None).map_err(|e| text(&e))?;
    all.remove(0).try_into().map_err(|_| "the voice model gave an unknown answer".into())
}

/// The letters as the model knows them: taken apart from their marks, without signs that are not spoken.
fn plain(text: &str) -> String {
    let mut out = String::new();
    for c in text.nfkd() {
        let c = match c {
            '–' | '‑' | '—' => '-',
            '“' | '”' | '«' | '»' => '"',
            '‘' | '’' | '´' | '`' => '\'',
            '_' | '[' | ']' | '|' | '/' | '#' | '*' | '<' | '>' | '\\' => ' ',
            'ـ' => continue,
            c if c.is_whitespace() => ' ',
            c => c,
        };
        if c == ' ' && (out.is_empty() || out.ends_with(' ')) {
            continue;
        }
        if matches!(c, ',' | '.' | '!' | '?' | ';' | ':' | '،' | '؟' | '؛') && out.ends_with(' ') {
            out.pop();
        }
        out.push(c);
    }
    let mut out = out.trim_end().to_string();
    if out.ends_with(char::is_alphanumeric) {
        out.push('.');
    }
    out
}

/// Cuts a text at the ends of its sentences into parts that are not too long.
fn parts(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let count = |s: &str| s.chars().count();
    for line in text.lines() {
        // Every line begins a part of its own.
        let mut open = false;
        let mut add = |piece: &str| {
            let piece = piece.trim();
            if piece.is_empty() {
                return;
            }
            match out.last_mut().filter(|last| open && count(last) + count(piece) < MOST) {
                Some(last) => {
                    last.push(' ');
                    *last += piece;
                }
                None => out.push(piece.to_string()),
            }
            open = true;
        };
        let mut sentence = String::new();
        for word in line.split_whitespace() {
            // A sentence without an end is cut too.
            if count(&sentence) + count(word) >= MOST {
                add(&std::mem::take(&mut sentence));
            }
            sentence.push(' ');
            sentence.extend(word.chars().take(MOST - 1));
            if word.ends_with(['.', '!', '?', '؟', '…', '。']) {
                add(&std::mem::take(&mut sentence));
            }
        }
        add(&sentence);
    }
    out
}

/// Takes the silence from both ends, except for a short moment.
fn trim(mut wave: Vec<f32>) -> Vec<f32> {
    let quiet = wave.iter().fold(0.0f32, |t, v| t.max(v.abs())) * 0.02;
    let rest = RATE as usize / 12;
    let loud = |v: &f32| v.abs() > quiet;
    let end = wave.iter().rposition(loud).map_or(wave.len(), |i| (i + rest).min(wave.len()));
    wave.truncate(end);
    let start = wave.iter().position(loud).map_or(0, |i| i.saturating_sub(rest));
    wave.split_off(start)
}

/// Numbers spread like a bell curve, always the same for the same seed.
struct Noise(u64);

impl Noise {
    fn even(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        ((self.0 >> 40) as f32 + 0.5) / (1u64 << 24) as f32
    }

    fn next(&mut self) -> f32 {
        let (a, b) = (self.even(), self.even());
        (-2.0 * a.ln()).sqrt() * (b * std::f32::consts::TAU).cos()
    }
}

impl Speaker {
    fn load(folder: &Path, voice: &Path) -> Result<Self, String> {
        let model = |i: usize| Model::load_file(folder.join(FILES[i])).map_err(|e| e.to_string());
        let letters = read(&folder.join(FILES[4]))?;
        let letters = letters.as_array().ok_or("the voice model is damaged")?;
        let voice = read(voice)?;
        Ok(Self {
            length: model(0)?,
            text: model(1)?,
            sound: model(2)?,
            last: model(3)?,
            letters: letters.iter().map(|v| v.as_i64().unwrap_or(-1) as i32).collect(),
            tone: table(&voice, "style_ttl", [1, 50, 256])?,
            pace: table(&voice, "style_dp", [1, 8, 16])?,
        })
    }

    /// One part as samples. `tell` is called after every round and stops the work by returning false.
    fn say(
        &self,
        text: &str,
        language: &str,
        speed: f32,
        tell: &mut dyn FnMut(f32) -> bool,
    ) -> Result<Vec<f32>, String> {
        let text = if language == "ar" { numbers::spell(text) } else { numbers::latin(text) };
        let text = format!("<{language}>{}</{language}>", plain(&text));
        let known = |c: char| self.letters.get(c as usize).copied().filter(|i| *i >= 0);
        let ids: Vec<i32> = text.chars().filter_map(known).collect();
        let ids = NdTensor::from_data([1, ids.len()], ids);
        let all = NdTensor::<f32, 3>::full([1, 1, ids.size(1)], 1.0);
        let seconds: NdTensor<f32, 1> = run(
            &self.length,
            vec![
                ("text_ids", ids.view().into()),
                ("style_dp", self.pace.view().into()),
                ("text_mask", all.view().into()),
            ],
        )?;
        let seconds = (seconds[[0]] / speed).clamp(0.1, 120.0);
        let samples = (seconds * RATE as f32) as usize;
        let words: NdTensor<f32, 3> = run(
            &self.text,
            vec![
                ("text_ids", ids.view().into()),
                ("style_ttl", self.tone.view().into()),
                ("text_mask", all.view().into()),
            ],
        )?;
        let steps = samples.div_ceil(STEP);
        let mut noise = Noise(0x9e37_79b9_7f4a_7c15);
        let mut sound = NdTensor::from_fn([1, DEEP, steps], |_| noise.next());
        let whole = NdTensor::<f32, 3>::full([1, 1, steps], 1.0);
        let rounds = NdTensor::from([ROUNDS as f32]);
        for round in 0..ROUNDS {
            let now = NdTensor::from([round as f32]);
            sound = run(
                &self.sound,
                vec![
                    ("noisy_latent", sound.view().into()),
                    ("text_emb", words.view().into()),
                    ("style_ttl", self.tone.view().into()),
                    ("text_mask", all.view().into()),
                    ("latent_mask", whole.view().into()),
                    ("current_step", now.view().into()),
                    ("total_step", rounds.view().into()),
                ],
            )?;
            if !tell((round + 1) as f32 / (ROUNDS + 1) as f32) {
                return Err("cancelled".into());
            }
        }
        let wave: NdTensor<f32, 2> = run(&self.last, vec![("latent", sound.view().into())])?;
        let mut wave = wave.to_vec();
        wave.truncate(samples);
        Ok(trim(wave))
    }
}

/// Speaks a text with the model in `folder` and a voice file, into the WAV file `out`.
/// `speed` 1 is usual. Returns what is said when.
pub fn speak(
    folder: &Path,
    voice: &Path,
    (text, language, speed): (&str, &str, f32),
    out: &Path,
    tell: &mut dyn FnMut(f32) -> bool,
) -> Result<Vec<Part>, String> {
    let pieces = parts(text);
    if !pieces.iter().any(|p| p.chars().any(char::is_alphanumeric)) {
        return Err("write what should be said first".into());
    }
    let speaker = Speaker::load(folder, voice)?;
    let (mut sound, mut said) = (Vec::new(), Vec::new());
    let count = pieces.len() as f32;
    for (i, text) in pieces.into_iter().enumerate() {
        if i > 0 {
            sound.resize(sound.len() + (PAUSE * RATE as f32) as usize, 0.0);
        }
        let start = sound.len() as f32 / RATE as f32;
        sound.extend(speaker.say(&text, language, speed, &mut |p| tell((i as f32 + p) / count))?);
        said.push(Part { text, start, end: sound.len() as f32 / RATE as f32 });
    }
    // As loud as recorded speech usually is.
    let top = sound.iter().fold(0.0f32, |t, v| t.max(v.abs()));
    let gain = if top > 0.01 { 0.8 / top } else { 1.0 };
    let count = sound.len();
    let data = wav(sound.into_iter().map(|v| v * gain), count, 1, RATE);
    std::fs::create_dir_all(out.parent().ok_or("no folder")?).map_err(|e| e.to_string())?;
    std::fs::write(out, data).map_err(|e| e.to_string())?;
    Ok(said)
}

/// A 16-bit WAV file of `count` samples, those of all channels in turn.
pub(crate) fn wav(samples: impl Iterator<Item = f32>, count: usize, channels: u16, rate: u32) -> Vec<u8> {
    let bytes = count as u32 * 2;
    let mut data = Vec::with_capacity(bytes as usize + 44);
    data.extend(b"RIFF");
    data.extend((36 + bytes).to_le_bytes());
    data.extend(b"WAVEfmt \x10\0\0\0\x01\0");
    data.extend(channels.to_le_bytes());
    data.extend(rate.to_le_bytes());
    data.extend((rate * 2 * channels as u32).to_le_bytes());
    data.extend((2 * channels).to_le_bytes());
    data.extend(b"\x10\0data");
    data.extend(bytes.to_le_bytes());
    data.extend(samples.flat_map(|v| ((v.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes()));
    data
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn texts_are_cut_at_sentences() {
        let text = "مرحبا بكم. كيف الحال؟\nسطر ثان";
        assert_eq!(parts(text), ["مرحبا بكم. كيف الحال؟", "سطر ثان"]);
        let long = "كلمة ".repeat(200);
        let cut = parts(&long);
        assert!(cut.len() > 2 && cut.iter().all(|p| p.chars().count() <= MOST));
        assert_eq!(cut.join(" ").split_whitespace().count(), 200);
        assert!(parts(" \n ").is_empty());
    }

    #[test]
    fn signs_that_are_not_spoken_are_left_out() {
        assert_eq!(plain("  قال :  «نعم»  "), "قال: \"نعم\"");
        assert_eq!(plain("a_b"), "a b.");
        assert_eq!(plain("</ar>x"), "ar x.");
    }

    #[test]
    fn silence_at_the_ends_is_taken_out() {
        let mut wave = vec![0.001; 100_000];
        wave[40_000] = -0.5;
        wave[50_000] = 0.5;
        assert_eq!(trim(wave).len(), 10_000 + 2 * (RATE as usize / 12));
        assert_eq!(trim(vec![0.0; 50]).len(), 50);
    }

    #[test]
    fn noise_is_spread_evenly_around_zero() {
        let mut noise = Noise(7);
        let all: Vec<f32> = (0..20_000).map(|_| noise.next()).collect();
        let mean = all.iter().sum::<f32>() / 20_000.0;
        let spread = all.iter().map(|v| v * v).sum::<f32>() / 20_000.0;
        assert!(mean.abs() < 0.03 && (spread - 1.0).abs() < 0.05 && all.iter().all(|v| v.is_finite()));
    }
}
