//! Finds the beats of music: where sounds begin, how fast they repeat, and the steady line of beats
//! that fits them best.
use crate::media;
use rayon::prelude::*;
use std::f32::consts::PI;
use std::path::Path;

pub(crate) const RATE: usize = 22050;
const WINDOW: usize = 1024;
const HOP: usize = 256;
/// Measurements a second.
const PACE: f32 = RATE as f32 / HOP as f32;
const BANDS: usize = 24;

/// The sound of a file as one channel, `RATE` numbers a second, for the first 40 minutes.
pub(crate) fn pcm(path: &Path) -> Result<Vec<i16>, String> {
    if !path.is_file() {
        return Err("file not found".into());
    }
    let out = media::tool("ffmpeg")
        .args(["-v", "quiet", "-nostdin", "-protocol_whitelist", "file,pipe", "-i"])
        .arg(media::input(path))
        .args(["-vn", "-t", "2400", "-ac", "1", "-ar", &RATE.to_string(), "-f", "s16le", "pipe:1"])
        .output()
        .map_err(|e| format!("sound needs ffmpeg installed ({e})"))?;
    Ok(out.stdout.as_chunks::<2>().0.iter().map(|b| i16::from_le_bytes(*b)).collect())
}

/// Seconds into the file of each beat. Fails when the sound has no clear beat.
pub fn find(path: &Path) -> Result<Vec<f32>, String> {
    let samples: Vec<f32> = pcm(path)?.into_iter().map(|v| v as f32 / 32768.0).collect();
    // Quiet recordings count like loud ones.
    let loudest = samples.iter().fold(0.0f32, |a, b| a.max(b.abs()));
    if loudest < 0.005 {
        return Err("no clear beat".into());
    }
    let samples: Vec<f32> = samples.iter().map(|s| s / loudest).collect();
    let onsets = onsets(&samples);
    let period = period(&onsets).ok_or("no clear beat")?;
    let beats = line(&onsets, period);
    if beats.len() < 6 {
        return Err("no clear beat".into());
    }
    Ok(beats.into_iter().map(|i| (i as f32 * HOP as f32 + WINDOW as f32 / 2.0) / RATE as f32).collect())
}

/// How strongly new sounds begin at each measurement, spread around 1.
fn onsets(samples: &[f32]) -> Vec<f32> {
    if samples.len() < WINDOW * 4 {
        return Vec::new();
    }
    let shape: Vec<f32> = (0..WINDOW).map(|i| 0.5 - 0.5 * (2.0 * PI * i as f32 / WINDOW as f32).cos()).collect();
    // Bands get wider upwards, as in hearing.
    let edge = |b: usize| (2.0 * (WINDOW as f32 / 4.0).powf(b as f32 / BANDS as f32)) as usize;
    let bands: Vec<[f32; BANDS]> = (0..(samples.len() - WINDOW) / HOP)
        .into_par_iter()
        .map(|i| {
            let part = &samples[i * HOP..i * HOP + WINDOW];
            let mut re: Vec<f32> = part.iter().zip(&shape).map(|(a, b)| a * b).collect();
            let mut im = vec![0.0; WINDOW];
            fourier(&mut re, &mut im);
            std::array::from_fn(|b| {
                let (from, to) = (edge(b), edge(b + 1).max(edge(b) + 1));
                let sum: f32 = (from..to).map(|k| (re[k] * re[k] + im[k] * im[k]).sqrt()).sum();
                (1.0 + 10.0 * sum / (to - from) as f32).ln()
            })
        })
        .collect();
    let mut rise = vec![0.0; bands.len()];
    for i in 2..bands.len() {
        rise[i] = (0..BANDS).map(|b| (bands[i][b] - bands[i - 2][b]).max(0.0)).sum();
    }
    // A steady tone only trembles.
    let mut sorted = rise.clone();
    sorted.sort_by(f32::total_cmp);
    if sorted[sorted.len() * 98 / 100] < 3.0 {
        return Vec::new();
    }
    // Loud and quiet parts of the music count the same.
    let around = (PACE * 1.5) as usize;
    let mut sums = vec![0.0f64; rise.len() + 1];
    for (i, v) in rise.iter().enumerate() {
        sums[i + 1] = sums[i] + *v as f64;
    }
    let mean = |i: usize| {
        let (a, b) = (i.saturating_sub(around), (i + around).min(rise.len()));
        ((sums[b] - sums[a]) / (b - a).max(1) as f64) as f32
    };
    (0..rise.len()).map(|i| ((rise[i] - mean(i)) / (mean(i) + 1.0)).clamp(0.0, 6.0)).collect()
}

/// Measurements from one beat to the next, or None when nothing repeats clearly.
fn period(onsets: &[f32]) -> Option<f32> {
    let (low, high) = ((PACE * 60.0 / 200.0) as usize, (PACE * 60.0 / 55.0) as usize);
    if onsets.len() < high * 4 {
        return None;
    }
    // Neighbours count a little, as the distance is seldom a whole number.
    let soft: Vec<f32> = (0..onsets.len())
        .map(|i| {
            let at = |d: isize| onsets.get((i as isize + d) as usize).copied().unwrap_or(0.0);
            0.5 * at(0) + 0.2 * (at(-1) + at(1)) + 0.05 * (at(-2) + at(2))
        })
        .collect();
    let mean = soft.iter().sum::<f32>() / soft.len() as f32;
    let flat: Vec<f32> = soft.iter().map(|v| v - mean).collect();
    let alike = |lag: usize| flat[lag..].iter().zip(&flat).map(|(a, b)| a * b).sum::<f32>() / (flat.len() - lag) as f32;
    let all = alike(0);
    if all < 1e-6 {
        return None;
    }
    let like: Vec<f32> = (0..=high * 2 + 1).into_par_iter().map(|lag| alike(lag) / all).collect();
    // Speeds near 120 a minute are the likeliest to be felt as the beat.
    let score = |lag: usize| {
        let away = (PACE * 60.0 / lag as f32 / 120.0).log2();
        (like[lag] + 0.5 * like[lag * 2].max(like[lag * 2 + 1]).max(like[lag * 2 - 1]))
            * (-0.5 * (away / 0.9).powi(2)).exp()
    };
    let best = (low.max(1)..=high).max_by(|a, b| score(*a).total_cmp(&score(*b)))?;
    if like[best] < 0.16 {
        return None;
    }
    let (a, b, c) = (like[best - 1], like[best], like[best + 1]);
    let bend = a - 2.0 * b + c;
    Some(best as f32 + if bend < 0.0 { (0.5 * (a - c) / bend).clamp(-0.5, 0.5) } else { 0.0 })
}

/// The line of measurements, about `period` apart, that meets the strongest beginnings.
fn line(onsets: &[f32], period: f32) -> Vec<usize> {
    let n = onsets.len();
    let (near, far) = ((period * 0.6) as usize, (period * 1.6) as usize);
    let mut total = vec![0.0f32; n];
    let mut before = vec![usize::MAX; n];
    for i in 0..n {
        let mut best = 0.0;
        for j in i.saturating_sub(far)..(i + 1).saturating_sub(near.max(1)) {
            let value = total[j] - 60.0 * ((i - j) as f32 / period).ln().powi(2);
            if value > best {
                (best, before[i]) = (value, j);
            }
        }
        total[i] = onsets[i] + best;
    }
    let tail = n.saturating_sub(period as usize + 1);
    let Some(mut at) = (tail..n).max_by(|a, b| total[*a].total_cmp(&total[*b])) else { return Vec::new() };
    let mut beats = vec![at];
    while before[at] != usize::MAX {
        at = before[at];
        beats.push(at);
    }
    beats.reverse();
    // Silence before and after the music has no beats.
    let heard = |i: &usize| {
        let (a, b) = (i.saturating_sub(4), (i + 5).min(n));
        onsets[a..b].iter().any(|v| *v > 0.5)
    };
    let first = beats.iter().position(heard).unwrap_or(0);
    let last = beats.iter().rposition(heard).map_or(0, |i| i + 1);
    beats[first.min(last)..last].to_vec()
}

/// The Fourier transform in place. The length is a power of two.
pub(crate) fn fourier(re: &mut [f32], im: &mut [f32]) {
    let n = re.len();
    let mut j = 0;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j |= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut size = 2;
    while size <= n {
        let (sin, cos) = (-2.0 * PI / size as f32).sin_cos();
        for start in (0..n).step_by(size) {
            let (mut c, mut s) = (1.0f32, 0.0f32);
            for k in start..start + size / 2 {
                let o = k + size / 2;
                let (x, y) = (re[o] * c - im[o] * s, re[o] * s + im[o] * c);
                (re[o], im[o]) = (re[k] - x, im[k] - y);
                (re[k], im[k]) = (re[k] + x, im[k] + y);
                (c, s) = (c * cos - s * sin, c * sin + s * cos);
            }
        }
        size *= 2;
    }
}
