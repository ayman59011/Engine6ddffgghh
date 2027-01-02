//! How loud a sound is from moment to moment, and its pitches, for layers that move with it.
//! Each file is listened to once; windows and exports of the same file share what was found.
use crate::beats::{fourier, pcm};
use crate::{resolve, shapes};
use rayon::prelude::*;
use std::f32::consts::PI;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::SystemTime;
use studio_core::*;
use tiny_skia::{Paint, Path as Outline_, PathBuilder, Pixmap, Transform};

const RATE: usize = crate::beats::RATE;
const WINDOW: usize = 1024;
const HOP: usize = 256;
/// Measurements a second.
const PACE: f32 = RATE as f32 / HOP as f32;
/// Pitches, from the lowest to the highest, each as much higher than the one before.
const PITCHES: usize = 40;
/// Of this many samples one is kept to draw the line.
const THIN: usize = 4;
/// Files that are remembered.
const KEPT: usize = 12;

#[derive(Default)]
struct Sound {
    /// Whole, bass and treble at each measurement, 0 to 1.
    parts: Vec<[f32; 3]>,
    pitches: Vec<[f32; PITCHES]>,
    line: Vec<f32>,
}

/// The value below which this part of all lie.
fn rank(mut all: Vec<f32>, part: f32) -> f32 {
    if all.is_empty() {
        return 0.0;
    }
    let i = ((all.len() - 1) as f32 * part) as usize;
    *all.select_nth_unstable_by(i, f32::total_cmp).1
}

impl Sound {
    fn of(samples: &[i16]) -> Self {
        if samples.len() < WINDOW {
            return Self::default();
        }
        let shape: Vec<f32> = (0..WINDOW).map(|i| 0.5 - 0.5 * (2.0 * PI * i as f32 / WINDOW as f32).cos()).collect();
        let bin = |hz: f32| (hz * WINDOW as f32 / RATE as f32).round() as usize;
        let (low, high) = (1..bin(170.0), bin(3000.0)..WINDOW / 2);
        let edge = |i: usize| 40.0 * 250f32.powf(i as f32 / PITCHES as f32) * WINDOW as f32 / RATE as f32;
        let (mut parts, mut pitches): (Vec<[f32; 3]>, Vec<[f32; PITCHES]>) = (0..(samples.len() - WINDOW) / HOP + 1)
            .into_par_iter()
            .map(|i| {
                let part = &samples[i * HOP..i * HOP + WINDOW];
                let mut re: Vec<f32> = part.iter().zip(&shape).map(|(a, b)| *a as f32 / 32768.0 * b).collect();
                let mut im = vec![0.0; WINDOW];
                fourier(&mut re, &mut im);
                let power: Vec<f32> = (0..WINDOW / 2).map(|k| re[k] * re[k] + im[k] * im[k]).collect();
                let sum = |r: std::ops::Range<usize>| power[r].iter().sum::<f32>().sqrt();
                let pitch = std::array::from_fn(|b| {
                    // The lowest pitches are closer together than what is measured.
                    let (from, to) = (edge(b), edge(b + 1));
                    if to - from < 1.0 {
                        let (k, f) = ((from + to) / 2.0, ((from + to) / 2.0).fract());
                        let k = k as usize;
                        return (power[k] * (1.0 - f) + power[(k + 1).min(WINDOW / 2 - 1)] * f).sqrt();
                    }
                    let (from, to) = (from as usize, (to as usize).min(WINDOW / 2));
                    // High pitches are weak in music, but heard as well.
                    power[from..to].iter().fold(0.0f32, |a, p| a.max(*p)).sqrt() * (from as f32 / 10.0).max(1.0).sqrt()
                });
                ([sum(1..WINDOW / 2), sum(low.clone()), sum(high.clone())], pitch)
            })
            .unzip();
        // From the quiet to the loud of this very sound, so that it shows in any recording.
        let whole = rank(parts.iter().map(|p| p[0]).collect(), 0.98);
        for part in 0..3 {
            let all: Vec<f32> = parts.iter().map(|p| p[part]).collect();
            // What is hardly there at all does not count as loud.
            let top = rank(all.clone(), 0.98).max(whole * if part == 0 { 1.0 } else { 0.02 }).max(0.02);
            let floor = rank(all, 0.2).min(top * 0.7);
            for p in &mut parts {
                p[part] = ((p[part] - floor) / (top - floor)).clamp(0.0, 1.0);
            }
        }
        let top = rank(pitches.iter().map(|p| p.iter().fold(0.0f32, |a, b| a.max(*b))).collect(), 0.98).max(0.02);
        for v in pitches.iter_mut().flatten() {
            *v = (1.0 + (*v / top).max(1e-6).log10() / 1.9).clamp(0.0, 1.0);
        }
        let mut line: Vec<f32> = samples
            .as_chunks::<THIN>()
            .0
            .iter()
            .map(|c| c.iter().map(|v| *v as f32).sum::<f32>() / THIN as f32 / 32768.0)
            .collect();
        let top = rank(line.iter().map(|v| v.abs()).collect(), 0.995).max(0.01);
        line.iter_mut().for_each(|v| *v = (*v / top).clamp(-1.0, 1.0));
        Self { parts, pitches, line }
    }

    /// The measurement whose middle is at this second of the file.
    fn at(&self, second: f32) -> Option<usize> {
        let i = (second * PACE - WINDOW as f32 / HOP as f32 / 2.0).round();
        // The first and last half window are like their neighbours.
        let last = self.parts.len() as f32 - 1.0;
        (i >= -3.0 && i <= last + 3.0 && last >= 0.0).then(|| i.clamp(0.0, last) as usize)
    }
}

type Kept = (PathBuf, Option<SystemTime>, Arc<OnceLock<Sound>>);

/// Listens to a file, or remembers it. What cannot be heard is silent.
fn listen(path: &Path) -> Arc<OnceLock<Sound>> {
    static ALL: Mutex<Vec<Kept>> = Mutex::new(Vec::new());
    let changed = std::fs::metadata(path).and_then(|m| m.modified()).ok();
    let cell = {
        let mut all = ALL.lock().unwrap_or_else(|e| e.into_inner());
        match all.iter().position(|k| k.0 == path && k.1 == changed) {
            // The last used is the last to be forgotten.
            Some(i) => {
                let k = all.remove(i);
                all.push(k);
            }
            None => {
                all.retain(|k| k.0 != path);
                if all.len() >= KEPT {
                    all.remove(0);
                }
                all.push((path.to_path_buf(), changed, Arc::default()));
            }
        }
        all[all.len() - 1].2.clone()
    };
    // Whoever comes second waits for the first.
    cell.get_or_init(|| pcm(path).map(|s| Sound::of(&s)).unwrap_or_default());
    cell
}

/// The sounds that count for a layer that follows `sound`, each with its layer.
struct Heard<'a> {
    all: Vec<(&'a Layer, Arc<OnceLock<Sound>>)>,
    named: bool,
}

/// How long a loud moment goes on to count, in seconds.
fn tail(smooth: f32) -> f32 {
    0.03 + smooth * smooth * 0.6 + smooth * 0.12
}

impl<'a> Heard<'a> {
    fn new(p: &'a Project, base: &Path, sound: u64) -> Self {
        let plays = |l: &&Layer| l.is_media() && l.freeze.is_none();
        let named = sound != 0 && p.layer(sound).is_some_and(|l| plays(&l));
        let fits = |l: &&Layer| plays(l) && if named { l.id == sound } else { l.visible && !l.muted };
        let all = p.layers.iter().filter(fits).filter_map(|l| {
            let (Content::Video { path, .. } | Content::Audio { path, .. }) = &l.content else { return None };
            Some((l, listen(&resolve(base, path))))
        });
        Self { all: all.collect(), named }
    }

    /// Each sound playing at `t`, with its measurement and how much its loudness lets it count.
    fn playing(&self, t: f32) -> impl Iterator<Item = (&Sound, &Layer, usize, f32)> {
        self.all.iter().filter_map(move |(l, sound)| {
            if t < l.start || t >= l.end {
                return None;
            }
            let sound = sound.get()?;
            let much = if self.named { 1.0 } else { (l.loudness(t) * l.fade(t)).min(1.0) };
            Some((sound, *l, sound.at(l.source_time(t)?)?, much)).filter(|s| s.3 > 0.0)
        })
    }

    /// The most of the last moments, which count less the longer ago they are.
    fn lasting(&self, t: f32, smooth: f32, mut add: impl FnMut(&Sound, usize, f32)) {
        let tail = tail(smooth);
        let steps = (tail * 4.0 * PACE).ceil() as usize;
        for i in 0..=steps {
            let ago = i as f32 / PACE;
            for (sound, _, at, much) in self.playing(t - ago) {
                add(sound, at, much * (-ago / tail).exp());
            }
        }
    }

    fn level(&self, t: f32, part: Part, smooth: f32) -> f32 {
        let part = match part {
            Part::Whole => 0,
            Part::Bass => 1,
            Part::Treble => 2,
        };
        let mut level = 0.0f32;
        self.lasting(t, smooth, |s, at, much| level = level.max(s.parts[at][part] * much));
        level
    }

    fn pitches(&self, t: f32, smooth: f32) -> [f32; PITCHES] {
        let mut all = [0.0f32; PITCHES];
        self.lasting(t, smooth, |s, at, much| {
            all.iter_mut().zip(&s.pitches[at]).for_each(|(a, v)| *a = a.max(v * much));
        });
        all
    }

    /// `count` places of the line around `t`, each -1 to 1.
    fn line(&self, t: f32, count: usize) -> Vec<f32> {
        let mut all = vec![0.0f32; count];
        for (sound, l, _, much) in self.playing(t) {
            let middle = l.source_time(t).unwrap_or(0.0) * (RATE / THIN) as f32;
            // Begins where the sound rises through the middle, so that a tone stands still.
            let value = |i: f32| sound.line.get(i as usize).copied().filter(|_| i >= 0.0).unwrap_or(0.0);
            let from = middle - count as f32;
            let rises = (0..120).map(|k| from + k as f32).find(|i| value(*i) <= 0.0 && value(i + 1.0) > 0.0);
            let from = rises.unwrap_or(from);
            for (i, a) in all.iter_mut().enumerate() {
                let at = from + i as f32 * 2.0;
                *a += (value(at) + value(at + 1.0)) / 2.0 * much;
            }
        }
        all
    }
}

/// The project with what its sounds do to its layers at `t`, or None if no layer moves with sound.
pub fn pushed(p: &Project, base: &Path, t: f32) -> Option<Project> {
    if !p.layers.iter().any(|l| l.react.is_some()) {
        return None;
    }
    let pushes: Vec<Push> = p
        .layers
        .iter()
        .map(|l| {
            let of = |r: &React| r.push(Heard::new(p, base, r.sound).level(t, r.part, r.smooth));
            l.react.as_ref().filter(|_| l.visible).map(of).unwrap_or_default()
        })
        .collect();
    let mut next = p.clone();
    next.layers.iter_mut().zip(pushes).for_each(|(l, push)| l.push = push);
    Some(next)
}

/// What a wave shows at `t`: how high each bar is, or the places of its line.
pub fn shown(p: &Project, base: &Path, w: &Wave, t: f32) -> Vec<f32> {
    let heard = Heard::new(p, base, w.sound);
    let steps = |v: f32| (v * 500.0).round() / 500.0;
    if w.kind == WaveKind::Line {
        return heard.line(t, 160).into_iter().map(steps).collect();
    }
    let pitches = heard.pitches(t, w.smooth);
    let count = w.count.clamp(4, 128) as usize;
    let bar = |i: f32, of: usize| {
        let at = i / (of.max(2) - 1) as f32 * (PITCHES - 1) as f32;
        let k = at.fract();
        let (a, b) = (pitches[at as usize], pitches[(at as usize + 1).min(PITCHES - 1)]);
        steps(a + (b - a) * k)
    };
    if w.kind == WaveKind::Circle {
        // The same on both sides, the lowest at the bottom.
        let half = count.div_ceil(2);
        return (0..count).map(|i| bar(i.min(count - 1 - i) as f32, half)).collect();
    }
    (0..count).map(|i| bar(i as f32, count)).collect()
}

/// Draws what is `shown`.
pub fn draw(w: &Wave, shown: &[f32]) -> Option<Pixmap> {
    let (wide, high) = (w.width, w.height);
    let mut pix = Pixmap::new(wide.ceil() as u32, high.ceil() as u32)?;
    let [r, g, b, a] = parse_color(&w.color)?;
    let mut paint = Paint { anti_alias: true, ..Paint::default() };
    paint.set_color_rgba8(r, g, b, a);
    let mut stroke = |path: Option<Outline_>, width: f32| {
        if let Some(path) = path {
            pix.stroke_path(&path, &paint, &shapes::round(width), Transform::identity(), None);
        }
    };
    let n = shown.len().max(1) as f32;
    match w.kind {
        WaveKind::Bars | WaveKind::Mirror => {
            let step = wide / n;
            let thick = (step * 0.62).min(high);
            for (i, v) in shown.iter().enumerate() {
                let x = (i as f32 + 0.5) * step;
                // A dot while it is silent.
                let long = (high - thick) * v;
                let (from, to) = if w.kind == WaveKind::Mirror {
                    ((high - long) / 2.0, (high + long) / 2.0)
                } else {
                    (high - thick / 2.0 - long, high - thick / 2.0)
                };
                stroke(shapes::trail(&[[x, from], [x, to + 0.01]]), thick);
            }
        }
        WaveKind::Line => {
            let thick = (high * 0.025).clamp(2.0, 14.0).min(high);
            let reach = (high - thick) / 2.0;
            let place = |(i, v): (usize, &f32)| {
                let k = i as f32 / (n - 1.0).max(1.0);
                // It calms down towards both ends.
                let calm = (k * (1.0 - k) * 6.0).min(1.0);
                [thick / 2.0 + k * (wide - thick), high / 2.0 - (v * calm).clamp(-1.0, 1.0) * reach]
            };
            let points: Vec<[f32; 2]> = shown.iter().enumerate().map(place).collect();
            stroke(shapes::trail(&points), thick);
        }
        WaveKind::Circle => {
            let out = wide.min(high) / 2.0;
            let inner = out * 0.58;
            let thick = (2.0 * PI * inner / n * 0.6).min(out * 0.3);
            for (i, v) in shown.iter().enumerate() {
                let (sin, cos) = ((i as f32 + 0.5) / n * 2.0 * PI + PI / 2.0).sin_cos();
                let end = inner + thick / 2.0 + (out - inner - thick) * v;
                let at = |r: f32| [wide / 2.0 + cos * r, high / 2.0 + sin * r];
                let mut b = PathBuilder::new();
                let ([x, y], [u, v]) = (at(inner), at(end));
                b.move_to(x, y);
                b.line_to(u, v);
                stroke(b.finish(), thick);
            }
        }
    }
    Some(pix)
}
