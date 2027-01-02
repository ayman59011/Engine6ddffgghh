//! Follows something in a video from frame to frame by comparing pictures. What was marked is looked for
//! near where it was last, moved, larger or smaller. Nothing is guessed: once it is gone, it stops there.
use crate::media;
use rayon::prelude::*;
use std::io::Read;
use std::path::Path;
use std::process::Stdio;

/// Where the thing is at a moment.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spot {
    /// Seconds into the file.
    pub t: f32,
    /// Its centre, as fractions of the picture.
    pub x: f32,
    pub y: f32,
    /// Its size, 1 where it was marked.
    pub size: f32,
}

/// Samples along each side of what is compared.
const SIDE: usize = 28;
/// How alike two pictures are at least, 1 being the same, to take one for the other.
const ALIKE: f32 = 0.55;
/// Seconds that something may be hidden, as behind a pole.
const HIDDEN: f32 = 0.25;
/// Most bytes of frames that are held.
const ROOM: f64 = 320e6;

/// A grey picture, and smaller copies of it, each half the size of the one before.
struct Grey {
    levels: Vec<(usize, usize, Vec<u8>)>,
}

impl Grey {
    fn new(w: usize, h: usize, data: Vec<u8>) -> Self {
        let mut levels = vec![(w, h, data)];
        while levels.len() < 4 {
            let (w, h, data) = &levels[levels.len() - 1];
            let (half_w, half_h) = (w / 2, h / 2);
            if half_w < 16 || half_h < 16 {
                break;
            }
            let mut out = Vec::with_capacity(half_w * half_h);
            for y in 0..half_h {
                for x in 0..half_w {
                    let at = |i: usize, j: usize| data[(y * 2 + j) * w + x * 2 + i] as u32;
                    out.push(((at(0, 0) + at(1, 0) + at(0, 1) + at(1, 1) + 2) / 4) as u8);
                }
            }
            levels.push((half_w, half_h, out));
        }
        Self { levels }
    }

    /// Brightness at a place in the largest picture's pixels, or None outside it.
    fn at(&self, level: usize, x: f32, y: f32) -> Option<f32> {
        let (w, h, data) = &self.levels[level];
        let k = (1 << level) as f32;
        let (x, y) = (x / k - 0.5, y / k - 0.5);
        if !(x >= 0.0 && y >= 0.0 && x < (*w - 1) as f32 && y < (*h - 1) as f32) {
            return None;
        }
        let (i, j) = (x as usize, y as usize);
        let (fx, fy) = (x - i as f32, y - j as f32);
        let one = |i: usize, j: usize| data[j * w + i] as f32;
        let across = |j: usize| one(i, j) + (one(i + 1, j) - one(i, j)) * fx;
        Some(across(j) + (across(j + 1) - across(j)) * fy)
    }
}

/// Centre in pixels, and size.
#[derive(Clone, Copy)]
struct Pose {
    x: f32,
    y: f32,
    size: f32,
}

/// The place and size being tried, as samples over a box.
struct Look {
    /// Half the width and height of the box that was marked, in pixels.
    half: (f32, f32),
}

/// Brightness at each sample, NaN outside the picture.
type Patch = Vec<f32>;

impl Look {
    /// Place of a sample in the box, -1 to 1.
    fn unit(i: usize, side: usize) -> (f32, f32) {
        let one = |v: usize| (v as f32 + 0.5) / side as f32 * 2.0 - 1.0;
        (one(i % side), one(i / side))
    }

    /// The middle of the box matters most, as its corners often show what is behind.
    fn weight(i: usize, side: usize) -> f32 {
        let (u, v) = Self::unit(i, side);
        (-1.3 * (u * u + v * v)).exp()
    }

    fn level(&self, size: f32, side: usize, picture: &Grey) -> usize {
        let gap = self.half.0.min(self.half.1) * 2.0 * size / side as f32;
        (gap.max(1.0).log2() as usize).min(picture.levels.len() - 1)
    }

    fn take(&self, picture: &Grey, p: Pose, side: usize) -> Patch {
        let level = self.level(p.size, side, picture);
        let one = |i| {
            let (u, v) = Self::unit(i, side);
            let (x, y) = (p.x + u * self.half.0 * p.size, p.y + v * self.half.1 * p.size);
            picture.at(level, x, y).unwrap_or(f32::NAN)
        };
        (0..side * side).map(one).collect()
    }

    /// Mean and spread over the samples that both have, and the part of the weight they make up.
    fn compare(a: &Patch, b: &Patch, side: usize) -> f32 {
        let (mut n, mut all) = (0.0, 0.0);
        let (mut sa, mut sb, mut saa, mut sbb, mut sab) = (0.0, 0.0, 0.0, 0.0, 0.0);
        for (i, (a, b)) in a.iter().zip(b).enumerate() {
            let w = Self::weight(i, side);
            all += w;
            if a.is_nan() || b.is_nan() {
                continue;
            }
            n += w;
            sa += w * a;
            sb += w * b;
            saa += w * a * a;
            sbb += w * b * b;
            sab += w * a * b;
        }
        if n < all * 0.6 {
            return -1.0;
        }
        let (va, vb) = (saa / n - (sa / n).powi(2), sbb / n - (sb / n).powi(2));
        if va < 1.0 || vb < 1.0 {
            return -1.0;
        }
        (sab / n - sa / n * sb / n) / (va * vb).sqrt()
    }

    /// Moves and sizes `p` so that the picture there is most like `model`, and says how alike it is.
    fn refine(&self, picture: &Grey, model: &Patch, mut p: Pose) -> (Pose, f32) {
        let mut best = (p, Self::compare(model, &self.take(picture, p, SIDE), SIDE));
        for _ in 0..12 {
            let now = self.take(picture, p, SIDE);
            let step = (1 << self.level(p.size, SIDE, picture)) as f32 * 0.7;
            let shifted = |x: f32, y: f32| self.take(picture, Pose { x: p.x + x, y: p.y + y, ..p }, SIDE);
            let (left, right, up, down) =
                (shifted(-step, 0.0), shifted(step, 0.0), shifted(0.0, -step), shifted(0.0, step));
            let usable: Vec<usize> = (0..SIDE * SIDE)
                .filter(|i| [model, &now, &left, &right, &up, &down].iter().all(|v| !v[*i].is_nan()))
                .collect();
            let total: f32 = usable.iter().map(|i| Self::weight(*i, SIDE)).sum();
            let mean = |v: &Patch| usable.iter().map(|i| Self::weight(*i, SIDE) * v[*i]).sum::<f32>() / total;
            let (mm, mn) = (mean(model), mean(&now));
            let spread = |v: &Patch, m: f32| {
                (usable.iter().map(|i| Self::weight(*i, SIDE) * (v[*i] - m).powi(2)).sum::<f32>() / total).sqrt()
            };
            let gain = spread(&now, mn) / spread(model, mm);
            if !gain.is_finite() || gain <= 0.0 {
                break;
            }
            // Least squares for a step right, down and in size.
            let (mut a, mut b) = ([[0.0f32; 3]; 3], [0.0f32; 3]);
            for i in usable {
                let w = Self::weight(i, SIDE);
                let (u, v) = Self::unit(i, SIDE);
                let (gx, gy) = ((right[i] - left[i]) / (2.0 * step), (down[i] - up[i]) / (2.0 * step));
                let g = [gx, gy, gx * u * self.half.0 + gy * v * self.half.1];
                let miss = (model[i] - mm) * gain - (now[i] - mn);
                for r in 0..3 {
                    b[r] += w * g[r] * miss;
                    (0..3).for_each(|c| a[r][c] += w * g[r] * g[c]);
                }
            }
            let Some([dx, dy, ds]) = solve(a, b) else { break };
            let most = self.half.0.max(self.half.1) * 0.5;
            p.x += dx.clamp(-most, most);
            p.y += dy.clamp(-most, most);
            p.size = (p.size + ds.clamp(-0.1, 0.1) * p.size).clamp(0.05, 20.0);
            let alike = Self::compare(model, &self.take(picture, p, SIDE), SIDE);
            if alike > best.1 {
                best = (p, alike);
            }
            if dx.hypot(dy) < 0.01 && ds.abs() < 2e-4 {
                break;
            }
        }
        best
    }
}

fn solve(mut a: [[f32; 3]; 3], mut b: [f32; 3]) -> Option<[f32; 3]> {
    // A little weight on staying put keeps plain surfaces from running off.
    let trace = a[0][0] + a[1][1] + a[2][2];
    for (i, row) in a.iter_mut().enumerate() {
        row[i] += trace * 1e-5 + 1e-6;
    }
    for i in 0..3 {
        let pivot = (i..3).max_by(|x, y| a[*x][i].abs().total_cmp(&a[*y][i].abs()))?;
        a.swap(i, pivot);
        b.swap(i, pivot);
        for r in i + 1..3 {
            let k = a[r][i] / a[i][i];
            let row = a[i];
            (i..3).for_each(|c| a[r][c] -= k * row[c]);
            b[r] -= k * b[i];
        }
    }
    let mut x = [0.0; 3];
    for i in (0..3).rev() {
        x[i] = (b[i] - (i + 1..3).map(|c| a[i][c] * x[c]).sum::<f32>()) / a[i][i];
    }
    x.iter().all(|v| v.is_finite()).then_some(x)
}

/// Follows `start` through the frames in the order given. Ends early where it is lost.
fn walk<'a>(
    frames: impl Iterator<Item = &'a Vec<u8>>,
    (w, h): (usize, usize),
    look: &Look,
    first: &Grey,
    start: Pose,
    patience: usize,
    mut tell: impl FnMut() -> bool,
) -> Result<Vec<Option<Pose>>, String> {
    const ROUGH: usize = 14;
    // The marked picture never changes, so errors do not add up. The recent one knows how it looks by now.
    let marked = look.take(first, start, SIDE);
    let mut recent = marked.clone();
    let mut rough = look.take(first, start, ROUGH);
    let (mut at, mut speed, mut missed) = (start, (0.0, 0.0), 0);
    let mut usual = 1.0;
    let mut found: Vec<Option<Pose>> = Vec::new();
    for frame in frames {
        if !tell() {
            return Err("cancelled".into());
        }
        let picture = Grey::new(w, h, frame.clone());
        let guess = (at.x + speed.0, at.y + speed.1);
        let reach = (look.half.0.max(look.half.1) * at.size * 0.9).max(w as f32 * 0.03) * (1.0 + missed as f32 * 0.3);
        let reach = reach.min(w as f32 * 0.25);
        let step = (look.half.0.min(look.half.1) * at.size / ROUGH as f32 * 1.6).clamp(1.0, 6.0);
        let count = (reach / step).ceil() as i32;
        let tries = (-count..=count).into_par_iter().flat_map_iter(|j| (-count..=count).map(move |i| (i, j)));
        let tried = tries.map(|(i, j)| {
            let p = Pose { x: guess.0 + i as f32 * step, y: guess.1 + j as f32 * step, size: at.size };
            let far = (i * i + j * j) as f32 / (count * count).max(1) as f32;
            // Among things that look the same, the nearer one.
            (Look::compare(&rough, &look.take(&picture, p, ROUGH), ROUGH) - 0.08 * far, p)
        });
        let Some((_, place)) = tried.max_by(|a, b| a.0.total_cmp(&b.0)) else { break };
        let sizes = [0.94, 1.0, 1.06].map(|k| Pose { size: at.size * k, ..place });
        let by = |model: &Patch| {
            let all = sizes.map(|p| look.refine(&picture, model, p));
            all.into_iter().max_by(|a, b| a.1.total_cmp(&b.1)).unwrap_or((place, -1.0))
        };
        let near = by(&recent);
        // From there the marked picture settles the exact place, if it still looks like that.
        let exact = look.refine(&picture, &marked, near.0);
        let (pose, alike) = if exact.1 > 0.75 || exact.1 > near.1 { exact } else { near };
        let inside = pose.x > 0.0 && pose.y > 0.0 && pose.x < w as f32 && pose.y < h as f32;
        let jump = (pose.size / at.size).ln().abs() < 0.1 + 0.01 * missed as f32;
        // A sudden change means that something else is there now. To come back it must look as it did.
        let drop = if missed > 0 { 0.12 } else { 0.25 };
        if alike < ALIKE.max(usual - drop) || !inside || !jump {
            missed += 1;
            found.push(None);
            if missed > patience {
                break;
            }
            (at.x, at.y) = guess;
            speed = (speed.0 * 0.8, speed.1 * 0.8);
            continue;
        }
        // After a gap the speed is not known from one step.
        let moved = (pose.x - at.x, pose.y - at.y);
        speed = if missed > 0 { speed } else { (speed.0 * 0.4 + moved.0 * 0.6, speed.1 * 0.4 + moved.1 * 0.6) };
        missed = 0;
        usual += (alike - usual) * 0.2;
        at = pose;
        found.push(Some(pose));
        if alike > 0.7 {
            let now = look.take(&picture, pose, SIDE);
            for (r, n) in recent.iter_mut().zip(now) {
                if !n.is_nan() {
                    *r = if r.is_nan() { n } else { *r + (n - *r) * 0.15 };
                }
            }
            rough = half(&recent);
        }
    }
    while found.last().is_some_and(Option::is_none) {
        found.pop();
    }
    Ok(found)
}

/// A patch with half as many samples along each side.
fn half(p: &Patch) -> Patch {
    let n = SIDE / 2;
    let one = |i: usize| {
        let at = |a: usize, b: usize| p[(i / n * 2 + b) * SIDE + i % n * 2 + a];
        (at(0, 0) + at(1, 0) + at(0, 1) + at(1, 1)) / 4.0
    };
    (0..n * n).map(one).collect()
}

/// Follows what is in `area` (left, top, width and height as fractions of the picture) at second `at` of a
/// video, both ways, through seconds `from` to `to`. The result is in order of time and covers the part
/// where it was seen. `tell` gets the part done, 0 to 1, and stops the work by returning false.
pub fn follow(
    file: &Path,
    (from, to): (f32, f32),
    at: f32,
    area: [f32; 4],
    tell: &mut dyn FnMut(f32) -> bool,
) -> Result<Vec<Spot>, String> {
    let info = media::probe(file)?;
    if info.width == 0 || info.height == 0 {
        return Err("no usable picture in this video".into());
    }
    let shape = info.height as f64 / info.width as f64;
    let sizes = [(480.0, 30.0), (360.0, 30.0), (360.0, 15.0), (240.0, 15.0)];
    let fits = |s: &&(f64, f64)| s.0 * s.0 * shape * s.1 * f64::from(to - from) < ROOM;
    let (w, fps) = sizes.iter().find(fits).ok_or("this clip is too long to follow: split it first")?;
    let w = w.min(info.width as f64).round().max(32.0) as usize;
    let h = ((w as f64 * shape).round() as usize).max(32);
    let mut child = media::tool("ffmpeg")
        .args(["-v", "quiet", "-nostdin", "-protocol_whitelist", "file,pipe"])
        .args(["-ss", &from.to_string(), "-t", &(to - from).to_string(), "-i"])
        .arg(media::input(file))
        .args(["-an", "-vf", &format!("fps={fps},scale={w}:{h}:flags=area")])
        .args(["-f", "rawvideo", "-pix_fmt", "gray", "pipe:1"])
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|e| format!("video needs ffmpeg installed ({e})"))?;
    let mut frames = Vec::new();
    let total = ((to - from) * *fps as f32).max(1.0);
    let mut going = true;
    if let Some(mut out) = child.stdout.take() {
        let mut data = vec![0; w * h];
        while going && out.read_exact(&mut data).is_ok() {
            frames.push(data.clone());
            going = tell((frames.len() as f32 / total).min(1.0) * 0.3);
        }
    }
    let _ = child.kill();
    let _ = child.wait();
    if !going {
        return Err("cancelled".into());
    }
    if frames.is_empty() {
        return Err("no usable picture in this video".into());
    }

    let fps = *fps as f32;
    let here = (((at - from) * fps).round().max(0.0) as usize).min(frames.len() - 1);
    let half = (area[2] * w as f32 / 2.0, area[3] * h as f32 / 2.0);
    if !(half.0 >= 3.0 && half.1 >= 3.0) {
        return Err("the marked box is too small to follow".into());
    }
    let look = Look { half };
    let start = Pose { x: (area[0] + area[2] / 2.0) * w as f32, y: (area[1] + area[3] / 2.0) * h as f32, size: 1.0 };
    let first = Grey::new(w, h, frames[here].clone());
    let patch: Vec<f32> = look.take(&first, start, SIDE).into_iter().filter(|v| !v.is_nan()).collect();
    let mean = patch.iter().sum::<f32>() / patch.len().max(1) as f32;
    let spread = (patch.iter().map(|v| (v - mean).powi(2)).sum::<f32>() / patch.len().max(1) as f32).sqrt();
    if patch.len() < SIDE * SIDE * 6 / 10 || spread < 2.5 {
        return Err("there is nothing to hold on to here: mark a part with more detail".into());
    }

    let (mut done, all) = (0, frames.len() as f32);
    let mut count = || {
        done += 1;
        tell(0.3 + 0.7 * (done as f32 / all).min(1.0))
    };
    let patience = (HIDDEN * fps) as usize;
    let after = walk(frames[here + 1..].iter(), (w, h), &look, &first, start, patience, &mut count)?;
    let before = walk(frames[..here].iter().rev(), (w, h), &look, &first, start, patience, &mut count)?;
    let spot = |(i, p): (usize, Option<Pose>)| {
        p.map(|p| Spot { t: from + i as f32 / fps, x: p.x / w as f32, y: p.y / h as f32, size: p.size })
    };
    let count = before.len();
    let all = before.into_iter().rev().chain([Some(start)]).chain(after);
    Ok(all.enumerate().map(|(i, p)| (here - count + i, p)).filter_map(spot).collect())
}
