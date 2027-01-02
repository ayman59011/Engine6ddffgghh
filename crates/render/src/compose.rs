//! Music and short sounds made by the app itself, so that nobody else has rights to them.
//! The same wish always gives the same sound.
use std::f32::consts::TAU;
use std::path::Path;

const RATE: f32 = 44100.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mood {
    Calm,
    Happy,
    Beat,
    Cinema,
    Lofi,
}

impl Mood {
    pub const ALL: [Mood; 5] = [Mood::Calm, Mood::Happy, Mood::Beat, Mood::Cinema, Mood::Lofi];

    pub fn name(self) -> &'static str {
        match self {
            Mood::Calm => "calm",
            Mood::Happy => "happy",
            Mood::Beat => "beat",
            Mood::Cinema => "cinema",
            Mood::Lofi => "lofi",
        }
    }

    /// Beats in a minute that suit it.
    pub fn tempo(self) -> f32 {
        match self {
            Mood::Calm => 72.0,
            Mood::Happy => 116.0,
            Mood::Beat => 104.0,
            Mood::Cinema => 84.0,
            Mood::Lofi => 78.0,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Wish {
    pub mood: Mood,
    pub seconds: f32,
    /// Beats in a minute.
    pub tempo: f32,
    /// Another number is another piece.
    pub number: u32,
}

/// Short sounds by their names.
pub const EFFECTS: [&str; 14] = [
    "click", "pop", "ding", "bell", "whoosh", "swipe", "rise", "hit", "error", "success", "key", "shutter", "heart",
    "coin",
];

struct Chance(u64);

impl Chance {
    fn new(seed: u32) -> Self {
        Self((seed as u64 + 1).wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1)
    }

    /// From 0 to 1.
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 40) as f32 / (1u64 << 24) as f32
    }

    fn below(&mut self, n: usize) -> usize {
        ((self.next() * n as f32) as usize).min(n - 1)
    }

    /// From -1 to 1.
    fn noise(&mut self) -> f32 {
        self.next() * 2.0 - 1.0
    }
}

/// How a note sounds.
#[derive(Clone, Copy)]
enum Voice {
    Piano,
    /// Electric and soft.
    Keys,
    Pluck,
    Strings,
    Bass,
}

#[derive(Clone)]
struct Mix {
    left: Vec<f32>,
    right: Vec<f32>,
}

impl Mix {
    fn new(seconds: f32) -> Self {
        let n = (seconds * RATE) as usize;
        Self { left: vec![0.0; n], right: vec![0.0; n] }
    }

    fn len(&self) -> usize {
        self.left.len()
    }

    /// Adds `f(seconds since the start)` for `length` seconds. `pan` is -1 to 1.
    fn add(&mut self, start: f32, length: f32, pan: f32, mut f: impl FnMut(f32) -> f32) {
        let from = (start.max(0.0) * RATE) as usize;
        let to = ((start + length) * RATE).max(0.0) as usize;
        let (l, r) = ((1.0 - pan) * 0.5, (1.0 + pan) * 0.5);
        for i in from..to.min(self.len()) {
            let v = f((i - from) as f32 / RATE);
            self.left[i] += v * l;
            self.right[i] += v * r;
        }
    }

    fn note(&mut self, voice: Voice, start: f32, length: f32, pitch: f32, loud: f32, pan: f32) {
        let hz = 440.0 * 2f32.powf((pitch - 69.0) / 12.0);
        let w = TAU * hz;
        // It starts without a click and ends within `rest` seconds after it is let go.
        let shape = |t: f32, rise: f32, rest: f32| (t / rise).min(1.0) * ((length + rest - t) / rest).clamp(0.0, 1.0);
        match voice {
            Voice::Piano => self.add(start, length + 0.5, pan, |t| {
                let s: f32 = (1..=7)
                    .map(|k| {
                        let k = k as f32;
                        // Strings are a little stiff, so the upper tones are slightly sharp.
                        let sharp = k * (1.0 + 0.0004 * k * k);
                        (w * sharp * t).sin() * (-t * (0.9 + 0.7 * k)).exp() / k.powf(1.5)
                    })
                    .sum();
                s * loud * shape(t, 0.004, 0.5)
            }),
            Voice::Keys => self.add(start, length + 0.4, pan, |t| {
                let wave =
                    (w * t + 1.1 * (-t * 3.5).exp() * (w * t).sin() + 0.25 * (-t * 9.0).exp() * (w * 7.0 * t).sin())
                        .sin();
                wave * loud * (-t * 1.1).exp() * (1.0 + 0.12 * (TAU * 4.6 * t).sin()) * shape(t, 0.006, 0.4)
            }),
            Voice::Pluck => self.add(start, length + 0.3, pan, |t| {
                let s: f32 =
                    (1..=6).map(|k| (w * k as f32 * t).sin() * (-t * (2.5 + 2.2 * k as f32)).exp() / k as f32).sum();
                s * loud * shape(t, 0.003, 0.3)
            }),
            Voice::Strings => self.add(start, length + 0.9, pan, |t| {
                let sway = 0.003 * (TAU * 5.1 * t).sin() * (t / 0.8).min(1.0);
                let s: f32 = [0.997, 1.0, 1.0035]
                    .iter()
                    .map(|off| {
                        let p = w * off * t + sway;
                        (1..=5).map(|k| (p * k as f32).sin() / (k as f32).powf(1.6)).sum::<f32>()
                    })
                    .sum();
                s * loud * 0.4 * shape(t, 0.45, 0.9)
            }),
            Voice::Bass => self.add(start, length + 0.08, pan, |t| {
                let s = (w * t).sin() + 0.35 * (2.0 * w * t).sin() * (-t * 5.0).exp() + 0.1 * (3.0 * w * t).sin();
                s * loud * (-t * 0.8).exp() * shape(t, 0.006, 0.08)
            }),
        }
    }

    fn kick(&mut self, at: f32, loud: f32) {
        self.add(at, 0.4, 0.0, |t| {
            (TAU * (48.0 * t + 4.5 * (1.0 - (-t * 30.0).exp()))).sin() * loud * (-t * 9.0).exp() * (t * 900.0).min(1.0)
        });
    }

    /// Noise with only its higher part, which the two values before it are needed for.
    fn hiss(&mut self, at: f32, length: f32, loud: f32, fall: f32, pan: f32, chance: &mut Chance) {
        let (mut a, mut b) = (0.0, 0.0);
        self.add(at, length, pan, |t| {
            let n = chance.noise();
            let v = n - 2.0 * a + b;
            (b, a) = (a, n);
            v * 0.3 * loud * (-t * fall).exp()
        });
    }

    fn snare(&mut self, at: f32, loud: f32, chance: &mut Chance) {
        self.add(at, 0.2, 0.0, |t| (TAU * (185.0 * t)).sin() * 0.5 * loud * (-t * 24.0).exp());
        self.add(at, 0.25, 0.1, |t| chance.noise() * 0.55 * loud * (-t * 19.0).exp());
    }

    fn clap(&mut self, at: f32, loud: f32, chance: &mut Chance) {
        for (i, late) in [0.0, 0.011, 0.023].into_iter().enumerate() {
            let fall = if i == 2 { 22.0 } else { 160.0 };
            self.hiss(at + late, 0.22, loud * 1.3, fall, -0.1, chance);
        }
    }

    /// Takes away what is above about `hz`.
    fn dull(&mut self, hz: f32) {
        let k = 1.0 - (-TAU * hz / RATE).exp();
        for side in [&mut self.left, &mut self.right] {
            let (mut a, mut b) = (0.0, 0.0);
            for v in side {
                a += (*v - a) * k;
                b += (a - b) * k;
                *v = b;
            }
        }
    }

    /// The sound of a large room, mixed in by `amount`.
    fn room(&mut self, amount: f32, seconds: f32) {
        for (side, spread) in [(&mut self.left, 0), (&mut self.right, 23)] {
            let dry = side.clone();
            let mut wet = vec![0.0f32; dry.len()];
            for delay in [1557usize, 1617, 1491, 1422, 1277, 1356] {
                let n = delay + spread;
                let keep = 10f32.powf(-3.0 * n as f32 / RATE / seconds);
                let (mut ring, mut at, mut soft) = (vec![0.0f32; n], 0, 0.0f32);
                for (i, out) in wet.iter_mut().enumerate() {
                    let v = ring[at];
                    soft += (v - soft) * 0.6;
                    ring[at] = dry[i] + soft * keep;
                    at = (at + 1) % n;
                    *out += v;
                }
            }
            for delay in [225usize, 556, 341] {
                let n = delay + spread;
                let (mut ring, mut at) = (vec![0.0f32; n], 0);
                for out in wet.iter_mut() {
                    let v = ring[at];
                    ring[at] = *out + v * 0.5;
                    *out = v - *out * 0.5;
                    at = (at + 1) % n;
                }
            }
            side.iter_mut().zip(wet).for_each(|(v, w)| *v += w * amount * 0.16);
        }
    }

    /// Brings everything to a usual loudness without going over the top.
    fn level(&mut self, loud: f32) {
        let n = self.len().max(1) as f32 * 2.0;
        let power = self.left.iter().chain(&self.right).map(|v| v * v).sum::<f32>() / n;
        let k = loud / power.sqrt().max(1e-6);
        for v in self.left.iter_mut().chain(&mut self.right) {
            *v = (*v * k).tanh() * 0.95;
        }
    }

    /// Only makes it as loud as it can be.
    fn full(&mut self) {
        let top = self.left.iter().chain(&self.right).fold(0.0f32, |t, v| t.max(v.abs())).max(1e-6);
        self.left.iter_mut().chain(&mut self.right).for_each(|v| *v *= 0.85 / top);
    }

    fn wav(&self) -> Vec<u8> {
        let samples = self.left.iter().zip(&self.right).flat_map(|(l, r)| [*l, *r]);
        crate::voice::wav(samples, self.len() * 2, 2, RATE as u32)
    }
}

/// Steps of a major scale and of a minor one.
const MAJOR: [f32; 7] = [0.0, 2.0, 4.0, 5.0, 7.0, 9.0, 11.0];
const MINOR: [f32; 7] = [0.0, 2.0, 3.0, 5.0, 7.0, 8.0, 10.0];

struct Key {
    root: f32,
    scale: [f32; 7],
}

impl Key {
    /// A step of the scale, which may be below the first or above the last.
    fn at(&self, step: i32) -> f32 {
        self.root + self.scale[step.rem_euclid(7) as usize] + 12.0 * step.div_euclid(7) as f32
    }
}

/// A short tune for one bar: the eighth it starts on, how many it lasts, and a step from the chord.
type Tune = Vec<(usize, usize, i32)>;

fn tune(chance: &mut Chance, busy: f32) -> Tune {
    let mut out = Vec::new();
    let (mut at, mut step) = (0, [0, 2, 4][chance.below(3)]);
    while at < 8 {
        let long = if chance.next() < busy { 1 } else { 2 + chance.below(2) };
        let long = long.min(8 - at);
        // A rest now and then lets it breathe.
        if at == 0 || chance.next() > 0.22 {
            // Notes on the beat belong to the chord.
            let on = if at % 4 == 0 { (step / 2) * 2 } else { step };
            out.push((at, long, on));
        }
        step = (step + [-2, -1, -1, 1, 1, 2][chance.below(6)]).clamp(-1, 7);
        at += long;
    }
    out
}

fn piece(wish: &Wish) -> Mix {
    let Wish { mood, number, .. } = *wish;
    let mut chance = Chance::new(number * 31 + mood as u32);
    let beat = 60.0 / wish.tempo.clamp(50.0, 180.0);
    let bar = beat * 4.0;
    let seconds = wish.seconds.clamp(4.0, 600.0);
    let roads: &[[i32; 4]] = match mood {
        Mood::Calm => &[[0, 4, 5, 3], [0, 2, 3, 4], [3, 0, 4, 5]],
        Mood::Happy => &[[0, 3, 4, 3], [0, 4, 5, 3], [0, 5, 3, 4]],
        Mood::Beat => &[[0, 5, 2, 6], [0, 3, 5, 4], [0, 6, 5, 6]],
        Mood::Cinema => &[[0, 5, 2, 6], [0, 3, 0, 4], [5, 6, 0, 0]],
        Mood::Lofi => &[[1, 4, 0, 5], [3, 2, 1, 0], [0, 5, 1, 4]],
    };
    let major = matches!(mood, Mood::Calm | Mood::Happy | Mood::Lofi);
    let key = Key { root: 48.0 + chance.below(9) as f32, scale: if major { MAJOR } else { MINOR } };
    let road = roads[chance.below(roads.len())];
    let busy = match mood {
        Mood::Calm | Mood::Cinema => 0.15,
        Mood::Lofi => 0.35,
        Mood::Happy | Mood::Beat => 0.55,
    };
    // Said, said again, answered, and said once more.
    let (first, second, third) = (tune(&mut chance, busy), tune(&mut chance, busy), tune(&mut chance, busy));
    let tunes = [&first, &second, &first, &third];
    // Off beats come a little late in the softer styles.
    let swing = if mood == Mood::Lofi { beat * 0.11 } else { 0.0 };

    let (mut tones, mut drums) = (Mix::new(seconds), Mix::new(seconds));
    let bars = (seconds / bar).ceil() as usize;
    let last = bars.saturating_sub(1);
    for n in 0..bars {
        let at = n as f32 * bar;
        // It builds up over the first bars and thins out at the end.
        let (begun, ending) = (n >= 2 || bars <= 6, n >= last && bars > 3);
        let full = (n >= 4 || bars <= 6) && !ending;
        let chord = if ending { 0 } else { road[n % 4] };
        let length = if ending { (seconds - at).max(bar) } else { bar };
        // Each chord is moved so that its notes stay close together.
        let low = if chord > 3 { chord - 7 } else { chord };
        let seventh = mood == Mood::Lofi;
        let notes: Vec<i32> = [0, 2, 4, 6].into_iter().take(if seventh { 4 } else { 3 }).map(|s| low + s).collect();
        let mut loose = |by: f32| (chance.next() - 0.5) * by;
        match mood {
            Mood::Calm => {
                for (i, s) in notes.iter().enumerate() {
                    tones.note(Voice::Strings, at, length, key.at(*s) + 12.0, 0.05, i as f32 * 0.5 - 0.5);
                }
                for i in 0..if ending { 1 } else { 8 } {
                    let s = [0, 2, 4, 7, 4, 2, 4, 2][i] + low;
                    tones.note(
                        Voice::Piano,
                        at + i as f32 * beat / 2.0 + loose(0.012),
                        beat * 2.0,
                        key.at(s),
                        0.13 + loose(0.03),
                        -0.25,
                    );
                }
            }
            Mood::Happy => {
                for i in 0..if ending { 1 } else { 8 } {
                    if [0, 2, 3, 5, 6].contains(&i) {
                        for (j, s) in notes.iter().enumerate() {
                            let late = j as f32 * 0.008;
                            tones.note(
                                Voice::Pluck,
                                at + i as f32 * beat / 2.0 + late,
                                beat * 0.5,
                                key.at(*s) + 12.0,
                                0.12 + loose(0.03),
                                0.3,
                            );
                        }
                    }
                }
            }
            Mood::Beat => {
                for i in 0..if ending { 1 } else { 16 } {
                    let s = notes[[0, 1, 2, 1][i % 4]];
                    let loud = 0.10 + if i % 4 == 0 { 0.03 } else { 0.0 } + loose(0.02);
                    tones.note(
                        Voice::Pluck,
                        at + i as f32 * beat / 4.0,
                        beat * 0.25,
                        key.at(s) + 12.0,
                        loud,
                        if i % 2 == 0 { -0.5 } else { 0.5 },
                    );
                }
                for s in &notes {
                    tones.note(Voice::Strings, at, length, key.at(*s), 0.035, 0.0);
                }
            }
            Mood::Cinema => {
                let grow = 0.6 + 0.4 * (n as f32 / bars as f32).min(1.0);
                for (i, s) in notes.iter().enumerate() {
                    tones.note(Voice::Strings, at, length, key.at(*s), 0.09 * grow, i as f32 * 0.5 - 0.5);
                    tones.note(Voice::Strings, at, length, key.at(*s) - 12.0, 0.06 * grow, 0.5 - i as f32 * 0.5);
                }
                for i in 0..if full { 8 } else { 0 } {
                    let s = notes[[0, 2, 1, 2][i % 4]];
                    tones.note(
                        Voice::Pluck,
                        at + i as f32 * beat / 2.0,
                        beat * 0.4,
                        key.at(s) + 12.0,
                        0.07 * grow,
                        0.35,
                    );
                }
            }
            Mood::Lofi => {
                for hit in if ending { vec![0.0] } else { vec![0.0, 2.5] } {
                    for (j, s) in notes.iter().enumerate() {
                        tones.note(
                            Voice::Keys,
                            at + hit * beat + j as f32 * 0.012 + loose(0.01),
                            beat * 2.0,
                            key.at(*s) + 12.0,
                            0.085,
                            j as f32 * 0.3 - 0.45,
                        );
                    }
                }
            }
        }
        // The lowest notes.
        let deep = key.at(low) - 12.0;
        let steps: &[(f32, f32)] = match mood {
            _ if !begun || ending => &[(0.0, 3.5)],
            Mood::Calm | Mood::Cinema => &[(0.0, 3.8)],
            Mood::Happy => &[(0.0, 0.9), (1.5, 0.4), (2.0, 0.9), (3.5, 0.4)],
            Mood::Beat => &[(0.0, 0.7), (0.75, 0.4), (1.5, 0.4), (2.0, 0.7), (2.75, 0.4), (3.5, 0.4)],
            Mood::Lofi => &[(0.0, 1.4), (2.5, 1.2)],
        };
        let loud = if matches!(mood, Mood::Calm | Mood::Cinema) { 0.16 } else { 0.26 };
        for (b, long) in steps {
            tones.note(Voice::Bass, at + b * beat, long * beat, deep, loud, 0.0);
        }
        // The tune.
        if begun && !ending && (n / 4 % 4 != 3 || bars <= 6) {
            let (voice, loud, up) = match mood {
                Mood::Calm => (Voice::Piano, 0.24, 24.0),
                Mood::Happy => (Voice::Piano, 0.22, 24.0),
                Mood::Beat => (Voice::Keys, 0.16, 24.0),
                Mood::Cinema => (Voice::Strings, 0.10, 24.0),
                Mood::Lofi => (Voice::Keys, 0.15, 24.0),
            };
            for (from, long, step) in tunes[n % 4] {
                let late = if from % 2 == 1 { swing } else { 0.0 };
                let start = at + *from as f32 * beat / 2.0 + late + loose(0.01);
                tones.note(voice, start, *long as f32 * beat / 2.0, key.at(low + step) + up - 12.0, loud, 0.12);
            }
        }
        // The drums.
        if full {
            for b in 0..4 {
                let t = at + b as f32 * beat;
                match mood {
                    Mood::Calm => {}
                    Mood::Happy => {
                        if b % 2 == 0 {
                            drums.kick(t, 0.6);
                        } else {
                            drums.clap(t, 0.3, &mut chance);
                        }
                        drums.hiss(t + beat / 2.0, 0.06, 0.16, 70.0, 0.3, &mut chance);
                    }
                    Mood::Beat => {
                        drums.kick(t, 0.8);
                        if b % 2 == 1 {
                            drums.clap(t, 0.32, &mut chance);
                        }
                        for (q, loud) in [(0.25, 0.08), (0.5, 0.2), (0.75, 0.08)] {
                            drums.hiss(t + q * beat, 0.07, loud, 55.0, 0.25, &mut chance);
                        }
                    }
                    Mood::Cinema => {
                        if b == 0 || (b == 3 && n % 4 == 3) {
                            drums.add(t, 1.2, 0.0, |t| {
                                (TAU * (52.0 * t + 1.2 * (1.0 - (-t * 14.0).exp()))).sin()
                                    * 0.55
                                    * (-t * 3.6).exp()
                                    * (t * 400.0).min(1.0)
                            });
                        }
                    }
                    Mood::Lofi => {
                        match b {
                            0 => drums.kick(t, 0.62),
                            2 => drums.kick(t + beat * 0.5 + swing, 0.5),
                            _ => drums.snare(t, 0.3, &mut chance),
                        }
                        drums.hiss(t, 0.05, 0.10, 75.0, 0.2, &mut chance);
                        drums.hiss(t + beat / 2.0 + swing, 0.05, 0.07, 75.0, 0.2, &mut chance);
                    }
                }
            }
        }
    }
    let (amount, long) = match mood {
        Mood::Calm => (0.5, 2.6),
        Mood::Cinema => (0.6, 3.2),
        Mood::Lofi => (0.25, 1.2),
        Mood::Happy | Mood::Beat => (0.22, 1.1),
    };
    tones.room(amount, long);
    drums.room(if mood == Mood::Cinema { 0.5 } else { 0.06 }, 0.9);
    if mood == Mood::Lofi {
        tones.dull(3800.0);
        drums.dull(6500.0);
        // An old record.
        for _ in 0..(seconds * 7.0) as usize {
            let (at, loud) = (chance.next() * seconds, 0.02 + 0.03 * chance.next());
            drums.hiss(at, 0.004, loud, 900.0, chance.noise() * 0.5, &mut chance);
        }
    }
    let mut out = tones;
    out.left.iter_mut().zip(&drums.left).for_each(|(a, b)| *a += b);
    out.right.iter_mut().zip(&drums.right).for_each(|(a, b)| *a += b);
    out.level(0.14);
    // It ends softly wherever it is cut.
    let (n, tail) = (out.len(), ((seconds * 0.25).min(2.5) * RATE) as usize);
    for side in [&mut out.left, &mut out.right] {
        for i in 0..tail.min(n) {
            side[n - 1 - i] *= (i as f32 / tail as f32).powf(0.7);
        }
    }
    out
}

/// Makes a piece of music as a WAV file.
pub fn music(wish: &Wish, out: &Path) -> Result<(), String> {
    write(out, piece(wish).wav())
}

/// Makes one of `EFFECTS` as a WAV file.
pub fn effect(name: &str, out: &Path) -> Result<(), String> {
    write(out, sound(name)?.wav())
}

fn write(out: &Path, data: Vec<u8>) -> Result<(), String> {
    std::fs::create_dir_all(out.parent().ok_or("no folder")?).map_err(|e| e.to_string())?;
    std::fs::write(out, data).map_err(|e| e.to_string())
}

fn sound(name: &str) -> Result<Mix, String> {
    let index = EFFECTS.iter().position(|e| *e == name);
    let index = index.ok_or_else(|| format!("the sounds are {}", EFFECTS.join(", ")))?;
    let mut chance = Chance::new(index as u32);
    let bell = |m: &mut Mix, at: f32, hz: f32, loud: f32, fall: f32| {
        for (k, part) in [(1.0, 1.0), (2.76, 0.5), (5.4, 0.25), (8.9, 0.12)] {
            m.add(at, 3.0, 0.0, |t| {
                (TAU * hz * k * t).sin() * part * loud * (-t * fall * (0.7 + 0.3 * k)).exp() * (t * 800.0).min(1.0)
            });
        }
    };
    // Noise through a narrow gate that moves with time: `hz` and how loud, each from the part done.
    fn wind(
        m: &mut Mix,
        length: f32,
        chance: &mut Chance,
        hz: impl Fn(f32) -> f32,
        loud: impl Fn(f32) -> f32,
        pan: f32,
    ) {
        for (side, from, to) in [(0, 1.0 - pan, 1.0 + pan), (1, 1.0 + pan, 1.0 - pan)] {
            let (mut low, mut band) = (0.0f32, 0.0f32);
            let n = (length * RATE) as usize;
            for i in 0..n.min(m.len()) {
                let p = i as f32 / n as f32;
                let f = 2.0 * (std::f32::consts::PI * hz(p) / RATE).sin();
                let high = chance.noise() - low - 0.7 * band;
                band += f * high;
                low += f * band;
                let v = band * loud(p) * (from + (to - from) * p) * 0.5;
                if side == 0 {
                    m.left[i] += v;
                } else {
                    m.right[i] += v;
                }
            }
        }
    }
    let hump = |p: f32| (p * std::f32::consts::PI).sin().powi(2);
    let mut m = Mix::new(match name {
        "click" | "pop" | "key" => 0.15,
        "swipe" | "shutter" => 0.35,
        "ding" | "bell" | "hit" => 2.2,
        "rise" => 2.5,
        "error" => 0.6,
        "whoosh" => 0.8,
        _ => 1.3,
    });
    match name {
        "click" => m.add(0.0, 0.05, 0.0, |t| {
            (TAU * 2100.0 * t).sin() * (-t * 190.0).exp() + 0.4 * (TAU * 620.0 * t).sin() * (-t * 110.0).exp()
        }),
        "pop" => m.add(0.0, 0.14, 0.0, |t| {
            (TAU * (380.0 * t + 2600.0 * t * t)).sin() * (-t * 32.0).exp() * (t * 900.0).min(1.0)
        }),
        "ding" => bell(&mut m, 0.0, 1318.5, 1.0, 2.6),
        "bell" => {
            bell(&mut m, 0.0, 659.3, 1.0, 2.0);
            bell(&mut m, 0.0, 663.0, 0.6, 2.2);
        }
        "whoosh" => wind(&mut m, 0.8, &mut chance, |p| 300.0 + 2600.0 * hump(p), hump, 0.8),
        "swipe" => wind(&mut m, 0.3, &mut chance, |p| 900.0 + 4200.0 * p, hump, -0.8),
        "rise" => {
            wind(&mut m, 2.4, &mut chance, |p| 300.0 + 6000.0 * p * p, |p| p * p, 0.0);
            m.add(0.0, 2.4, 0.0, |t| (TAU * (110.0 * t + 75.0 * t * t)).sin() * 0.25 * (t / 2.4).powi(2));
        }
        "hit" => {
            m.add(0.0, 2.0, 0.0, |t| {
                (TAU * (42.0 * t + 2.5 * (1.0 - (-t * 18.0).exp()))).sin() * (-t * 2.6).exp() * (t * 600.0).min(1.0)
            });
            m.add(0.0, 0.5, 0.0, |t| chance.noise() * 0.5 * (-t * 16.0).exp());
            m.room(0.5, 2.0);
        }
        "error" => {
            for at in [0.0, 0.24] {
                m.add(at, 0.18, 0.0, |t| {
                    let s: f32 =
                        (0..6).map(|k| (TAU * 155.0 * (2 * k + 1) as f32 * t).sin() / (2 * k + 1) as f32).sum();
                    s * (t * 200.0).min(1.0) * ((0.18 - t) * 120.0).clamp(0.0, 1.0)
                });
            }
        }
        "success" => {
            for (i, pitch) in [72.0, 76.0, 79.0, 84.0].into_iter().enumerate() {
                m.note(Voice::Pluck, i as f32 * 0.09, 0.5, pitch, 0.6, 0.0);
            }
            m.room(0.25, 1.0);
        }
        "key" => {
            m.add(0.0, 0.05, 0.0, |t| chance.noise() * (-t * 150.0).exp());
            m.add(0.035, 0.08, 0.0, |t| (TAU * 260.0 * t).sin() * 0.5 * (-t * 70.0).exp());
        }
        "shutter" => {
            for (at, loud) in [(0.0, 1.0), (0.09, 0.7)] {
                m.hiss(at, 0.07, loud, 70.0, 0.0, &mut chance);
                m.add(at, 0.05, 0.0, |t| (TAU * 410.0 * t).sin() * 0.4 * loud * (-t * 90.0).exp());
            }
        }
        "heart" => {
            for (at, loud) in [(0.0, 1.0), (0.28, 0.75)] {
                m.add(at, 0.3, 0.0, |t| {
                    (TAU * (52.0 * t + 0.8 * (1.0 - (-t * 30.0).exp()))).sin()
                        * loud
                        * (-t * 13.0).exp()
                        * (t * 200.0).min(1.0)
                });
            }
        }
        _ => {
            for (at, hz) in [(0.0, 987.8), (0.08, 1318.5)] {
                let long = if at > 0.0 { 1.0 } else { 0.08 };
                m.add(at, long, 0.0, |t| {
                    ((TAU * hz * t).sin() + 0.3 * (TAU * hz * 3.0 * t).sin())
                        * (-t * 4.5).exp()
                        * ((long - t) * 200.0).clamp(0.0, 1.0)
                });
            }
        }
    }
    m.full();
    Ok(m)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_mood_has_its_length_and_loudness_and_stays_the_same() {
        for mood in Mood::ALL {
            let wish = Wish { mood, seconds: 20.0, tempo: mood.tempo(), number: 3 };
            let m = piece(&wish);
            assert_eq!(m.len(), (20.0 * RATE) as usize);
            let all = || m.left.iter().chain(&m.right);
            assert!(all().all(|v| v.is_finite() && v.abs() <= 0.95), "{mood:?}");
            // No silence in it, no steady push to one side, and nothing cut off at the top.
            let parts: Vec<f32> = m
                .left
                .chunks(RATE as usize)
                .map(|c| (c.iter().map(|v| v * v).sum::<f32>() / c.len() as f32).sqrt())
                .collect();
            assert!(parts[..18].iter().all(|p| *p > 0.01 && *p < 0.4), "{mood:?} {parts:?}");
            assert!(all().sum::<f32>().abs() / (m.len() as f32) < 0.01, "{mood:?}");
            assert!((all().filter(|v| v.abs() > 0.9).count() as f32) < m.len() as f32 * 0.002, "{mood:?}");
            assert!(m.left.last().unwrap().abs() < 0.01);
            assert!(piece(&wish).left == m.left);
            assert!(piece(&Wish { number: 4, ..wish }).left != m.left);
        }
    }

    #[test]
    fn effects_begin_at_once_and_end_quietly() {
        for name in EFFECTS {
            let m = sound(name).unwrap();
            let top = |part: &[f32]| part.iter().fold(0.0f32, |t, v| t.max(v.abs()));
            assert!(top(&m.left).max(top(&m.right)) > 0.5, "{name}");
            assert!(top(&m.left[m.len() - 50..]) < 0.06, "{name}: {}", top(&m.left[m.len() - 50..]));
            assert!(m.left.iter().all(|v| v.is_finite()));
        }
        assert!(sound("no").is_err());
    }
}
