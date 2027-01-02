//! Fills a hole in a picture with similar parts of the rest of it, from a small copy of the picture to the
//! full size, so that large shapes come first and detail after (patch-based completion).
use rayon::prelude::*;
use std::cell::Cell;

pub type Px = [u8; 4];

/// A patch reaches this far from its middle.
const R: i32 = 3;
const NOWHERE: u32 = u32::MAX;

struct Level {
    w: i32,
    h: i32,
    px: Vec<Px>,
    hole: Vec<bool>,
    /// The mean colour around each pixel, with the hole as its edges alone would have it.
    mean: Vec<[i32; 3]>,
}

/// Numbers that look random but are always the same.
fn random(seed: u32) -> u32 {
    let mut v = seed.wrapping_mul(0x9E37_79B9) ^ 0x5bd1_e995;
    v ^= v >> 15;
    v = v.wrapping_mul(0x85eb_ca6b);
    v ^= v >> 13;
    v = v.wrapping_mul(0xc2b2_ae35);
    v ^ (v >> 16)
}

impl Level {
    /// Half the size. A pixel is part of the hole if any of its four was.
    fn half(&self) -> Self {
        let (w, h) = (self.w / 2, self.h / 2);
        let one = |i: i32| {
            let (x, y) = (i % w * 2, i / w * 2);
            let four = [(0, 0), (1, 0), (0, 1), (1, 1)].map(|(a, b)| ((y + b) * self.w + x + a) as usize);
            let hole = four.iter().any(|i| self.hole[*i]);
            let mut mean = [0; 4];
            for (c, mean) in mean.iter_mut().enumerate() {
                *mean = (four.iter().map(|i| self.px[*i][c] as u32).sum::<u32>() / 4) as u8;
            }
            (mean, hole)
        };
        let (px, hole) = (0..w * h).into_par_iter().map(one).unzip();
        Self { w, h, px, hole, mean: Vec::new() }
    }

    /// Middles of patches that lie in the picture and touch no hole.
    fn sources(&self) -> Vec<bool> {
        let (w, h) = (self.w as usize, self.h as usize);
        let near = grown(&self.hole, w, h, R as usize);
        let inside = |i: usize| {
            let (x, y) = ((i % w) as i32, (i / w) as i32);
            x >= R && y >= R && x < self.w - R && y < self.h - R
        };
        near.iter().enumerate().map(|(i, near)| !near && inside(i)).collect()
    }

    /// Takes out sources with colours that are not found beside the hole, so that nothing from another
    /// part of the picture, as a face, lands in it. They all stay if that leaves too few.
    fn fitting(&self, ok: Vec<bool>) -> Vec<bool> {
        const BINS: usize = 16;
        let (w, h) = (self.w as usize, self.h as usize);
        let bin = |p: &Px| [0, 1, 2].map(|c| p[c] as usize * BINS / 256);
        let beside = grown(&self.hole, w, h, (w.min(h) / 12).clamp(4, 24));
        let mut found = vec![0u32; BINS * BINS * BINS];
        let mut all = 0;
        for (_, p) in self.px.iter().enumerate().filter(|(i, _)| beside[*i] && !self.hole[*i]) {
            let [a, b, c] = bin(p);
            found[(a * BINS + b) * BINS + c] += 1;
            all += 1;
        }
        let least = all / 1500 + 1;
        // A colour a little beside one that was found is known too.
        let mut known = vec![false; found.len()];
        for (i, _) in found.iter().enumerate().filter(|(_, n)| **n >= least) {
            let near = |v: usize| v.saturating_sub(1)..(v + 2).min(BINS);
            for a in near(i / BINS / BINS) {
                for b in near(i / BINS % BINS) {
                    near(i % BINS).for_each(|c| known[(a * BINS + b) * BINS + c] = true);
                }
            }
        }
        // How many foreign pixels lie above and left of each, to count those of a patch at once.
        let mut sums = vec![0u32; (w + 1) * (h + 1)];
        for y in 0..h {
            let mut row = 0;
            for x in 0..w {
                let [a, b, c] = bin(&self.px[y * w + x]);
                row += !known[(a * BINS + b) * BINS + c] as u32;
                sums[(y + 1) * (w + 1) + x + 1] = sums[y * (w + 1) + x + 1] + row;
            }
        }
        let r = R as usize;
        let fits = |i: usize| {
            let (x, y) = (i % w, i / w);
            let at = |x: usize, y: usize| sums[y * (w + 1) + x];
            at(x + r + 1, y + r + 1) + at(x - r, y - r) - at(x - r, y + r + 1) - at(x + r + 1, y - r) <= 4
        };
        let some: Vec<bool> = ok.iter().enumerate().map(|(i, ok)| *ok && fits(i)).collect();
        let count = |v: &[bool]| v.iter().filter(|s| **s).count();
        if count(&some) >= (count(&ok) / 50).max(64) {
            some
        } else {
            ok
        }
    }

    fn means(&self) -> Vec<[i32; 3]> {
        let (w, h) = (self.w, self.h);
        let one = |i: i32| {
            let (x, y) = (i % w, i / w);
            let (mut sum, mut count) = ([0; 3], 0);
            for y in (y - R).max(0)..(y + R + 1).min(h) {
                for p in &self.px[(y * w + (x - R).max(0)) as usize..(y * w + (x + R + 1).min(w)) as usize] {
                    (0..3).for_each(|c| sum[c] += p[c] as i32);
                    count += 1;
                }
            }
            sum.map(|s| s / count)
        };
        (0..w * h).into_par_iter().map(one).collect()
    }

    /// How different the patches around two pixels are, or anything above `most`. What is at `b` should also
    /// be about as bright and of the colour that the edges of the hole lead to expect at `a`, or the middle
    /// of a large hole could turn into anything.
    fn differ(&self, a: u32, b: u32, most: u32) -> u32 {
        let expected = if self.mean.is_empty() {
            0
        } else {
            let (p, q) = (self.mean[a as usize], self.mean[b as usize]);
            (0..3).map(|c| (p[c] - q[c]).pow(2) as u32).sum::<u32>() / 2
        };
        if expected > most {
            return u32::MAX;
        }
        let most = most - expected;
        let (ax, ay) = (a as i32 % self.w, a as i32 / self.w);
        let (left, right) = (-R.min(ax), R.min(self.w - 1 - ax));
        let (mut sum, mut count) = (0, 0);
        for dy in -R..=R {
            if ay + dy < 0 || ay + dy >= self.h {
                continue;
            }
            let from = |i: u32| (i as i32 + dy * self.w + left) as usize;
            let n = (right - left + 1) as usize;
            let (p, q) = (&self.px[from(a)..][..n], &self.px[from(b)..][..n]);
            for (p, q) in p.iter().zip(q) {
                for c in 0..4 {
                    let d = p[c] as i32 - q[c] as i32;
                    sum += (d * d) as u32;
                }
            }
            count += n as u32;
            if sum > most.saturating_mul(49) {
                return u32::MAX;
            }
        }
        sum / count.max(1) + expected
    }
}

/// Every pixel within `r` of a marked one, in a square.
pub fn grown(marked: &[bool], w: usize, h: usize, r: usize) -> Vec<bool> {
    fn rows(v: &[bool], w: usize, h: usize, r: usize) -> Vec<bool> {
        let mut out = vec![false; v.len()];
        out.par_chunks_mut(w).zip(v.par_chunks(w)).for_each(|(out, row)| {
            // The first pixel that is not reached yet.
            let mut next = 0;
            for x in row.iter().enumerate().filter(|(_, m)| **m).map(|(x, _)| x) {
                let from = next.max(x.saturating_sub(r));
                next = (x + r + 1).min(w);
                out[from..next].fill(true);
            }
        });
        let mut turned = vec![false; v.len()];
        turned.par_chunks_mut(h).enumerate().for_each(|(x, column)| {
            column.iter_mut().enumerate().for_each(|(y, c)| *c = out[y * w + x]);
        });
        turned
    }
    if marked.is_empty() {
        return Vec::new();
    }
    rows(&rows(marked, w, h, r), h, w, r)
}

/// Spreads the colours around the hole into it, a pixel at a time.
fn spread(l: &mut Level) {
    let mut left: Vec<usize> = (0..l.px.len()).filter(|i| l.hole[*i]).collect();
    let mut open = l.hole.clone();
    while !left.is_empty() {
        let found: Vec<(usize, Option<Px>)> = left
            .iter()
            .map(|i| {
                let (x, y) = (*i as i32 % l.w, *i as i32 / l.w);
                let (mut sum, mut count) = ([0u32; 4], 0);
                for (dx, dy) in [(-1, 0), (1, 0), (0, -1), (0, 1), (-1, -1), (1, 1), (1, -1), (-1, 1)] {
                    let (x, y) = (x + dx, y + dy);
                    let j = (y * l.w + x) as usize;
                    if x >= 0 && y >= 0 && x < l.w && y < l.h && !open[j] {
                        (0..4).for_each(|c| sum[c] += l.px[j][c] as u32);
                        count += 1;
                    }
                }
                (*i, (count > 0).then(|| sum.map(|s| (s / count) as u8)))
            })
            .collect();
        let before = left.len();
        for (i, px) in found {
            if let Some(px) = px {
                (l.px[i], open[i]) = (px, false);
            }
        }
        left.retain(|i| open[*i]);
        if left.len() == before {
            break;
        }
    }
}

/// For each patch that touches the hole, the most similar one elsewhere.
struct Matches {
    /// Middles of the patches that touch the hole.
    targets: Vec<u32>,
    /// By pixel: where its match is, and how different that is.
    of: Vec<(u32, u32)>,
}

fn search(l: &Level, ok: &[bool], sources: &[u32], m: &mut Matches, passes: u32, wide: bool, seed: u32) {
    for pass in 0..passes {
        // What the neighbours found, moved along, and then places around the best one.
        let step = [1, 3, 1, 2][pass as usize % 4];
        let found: Vec<(u32, u32)> = m
            .targets
            .par_iter()
            .map(|&i| {
                let (x, y) = (i as i32 % l.w, i as i32 / l.w);
                let best = Cell::new(m.of[i as usize]);
                let offer = |j: i32, k: i32| {
                    if j < 0 || k < 0 || j >= l.w || k >= l.h {
                        return;
                    }
                    let one = (k * l.w + j) as u32;
                    let (at, least) = best.get();
                    if ok[one as usize] && one != at {
                        let d = l.differ(i, one, least);
                        if d < least {
                            best.set((one, d));
                        }
                    }
                };
                for (dx, dy) in [(-step, 0), (step, 0), (0, -step), (0, step)] {
                    let (x, y) = (x + dx, y + dy);
                    if x < 0 || y < 0 || x >= l.w || y >= l.h {
                        continue;
                    }
                    let (at, _) = m.of[(y * l.w + x) as usize];
                    if at != NOWHERE {
                        offer(at as i32 % l.w - dx, at as i32 / l.w - dy);
                    }
                }
                let mut r = seed.wrapping_add(pass).wrapping_mul(7919) ^ i.wrapping_mul(31);
                let mut next = || {
                    r = random(r);
                    r
                };
                if wide {
                    for _ in 0..4 {
                        let one = sources[next() as usize % sources.len()] as i32;
                        offer(one % l.w, one / l.w);
                    }
                }
                let at = best.get().0 as i32;
                let (cx, cy) = (at % l.w, at / l.w);
                let mut reach = if wide { 64 } else { 12 };
                while reach >= 1 {
                    let (a, b) = (next() as i32 & 0xffff, next() as i32 & 0xffff);
                    offer(cx + a % (2 * reach + 1) - reach, cy + b % (2 * reach + 1) - reach);
                    reach /= 2;
                }
                best.get()
            })
            .collect();
        for (i, found) in m.targets.iter().zip(found) {
            m.of[*i as usize] = found;
        }
    }
}

/// Gives each pixel of the hole the mean of what the matches around it have there, the best ones counting most.
fn vote(l: &mut Level, m: &Matches, deep: &[f32]) {
    let mut all: Vec<u32> = m.targets.iter().map(|i| m.of[*i as usize].1).collect();
    all.sort_unstable();
    let usual = (all[all.len() / 2] as f32).max(4.0);
    let holes: Vec<usize> = (0..l.px.len()).filter(|i| l.hole[*i]).collect();
    let made: Vec<Px> = holes
        .par_iter()
        .map(|&i| {
            let (x, y) = (i as i32 % l.w, i as i32 / l.w);
            let (mut sum, mut total) = ([0.0f32; 4], 0.0);
            for dy in -R..=R {
                for dx in -R..=R {
                    let (x, y) = (x + dx, y + dy);
                    if x < 0 || y < 0 || x >= l.w || y >= l.h {
                        continue;
                    }
                    let q = (y * l.w + x) as usize;
                    let (at, d) = m.of[q];
                    if at == NOWHERE {
                        continue;
                    }
                    let px = l.px[(at as i32 - dy * l.w - dx) as usize];
                    // What is nearer to the edge of the hole is surer.
                    let k = (-(d as f32) / usual).exp().max(1e-6) * deep[q];
                    (0..4).for_each(|c| sum[c] += px[c] as f32 * k);
                    total += k;
                }
            }
            if total > 0.0 {
                sum.map(|s| (s / total + 0.5) as u8)
            } else {
                l.px[i]
            }
        })
        .collect();
    holes.into_iter().zip(made).for_each(|(i, px)| l.px[i] = px);
}

/// How sure each pixel is, less so deeper in the hole.
fn sureness(l: &Level) -> Vec<f32> {
    let (w, h) = (l.w as usize, l.h as usize);
    let mut far: Vec<f32> = l.hole.iter().map(|h| if *h { 1e6 } else { 0.0 }).collect();
    for y in 0..h {
        for x in 0..w {
            let i = y * w + x;
            let up = if y > 0 { far[i - w] } else { 1e6 };
            let side = if x > 0 { far[i - 1] } else { 1e6 };
            far[i] = far[i].min(up.min(side) + 1.0);
        }
    }
    for y in (0..h).rev() {
        for x in (0..w).rev() {
            let i = y * w + x;
            let down = if y + 1 < h { far[i + w] } else { 1e6 };
            let side = if x + 1 < w { far[i + 1] } else { 1e6 };
            far[i] = far[i].min(down.min(side) + 1.0);
        }
    }
    far.into_iter().map(|d| 1.25f32.powf(-d.min(40.0))).collect()
}

fn solve(first: Level, tell: &mut dyn FnMut(f32) -> bool) -> Result<Level, String> {
    let mut levels = vec![first];
    loop {
        let l = &levels[levels.len() - 1];
        let next = l.half();
        let small = next.w.min(next.h) < 24 || next.sources().iter().filter(|s| **s).count() < 64;
        // Small enough once a few patches reach across the hole.
        let wide = grown(&l.hole.iter().map(|h| !h).collect::<Vec<_>>(), l.w as usize, l.h as usize, 3);
        if small || wide.iter().all(|w| *w) {
            break;
        }
        levels.push(next);
    }
    let count = levels.len();
    let all: f32 = (0..count).map(|i| 4f32.powi(i as i32)).sum();
    let mut done = 0.0;
    let mut before: Option<(i32, i32, Vec<(u32, u32)>)> = None;
    for n in (0..count).rev() {
        let mut l = levels.pop().ok_or("no picture")?;
        spread(&mut l);
        let ok = l.fitting(l.sources());
        let sources: Vec<u32> = (0..l.px.len() as u32).filter(|i| ok[*i as usize]).collect();
        if sources.is_empty() {
            return Ok(l);
        }
        let near = grown(&l.hole, l.w as usize, l.h as usize, R as usize);
        let targets: Vec<u32> = (0..l.px.len() as u32).filter(|i| near[*i as usize]).collect();
        let mut m = Matches { targets, of: vec![(NOWHERE, u32::MAX); l.px.len()] };
        for &i in &m.targets {
            let (x, y) = (i as i32 % l.w, i as i32 / l.w);
            let larger = before.as_ref().and_then(|(w, h, of)| {
                let (cx, cy) = ((x / 2).min(w - 1), (y / 2).min(h - 1));
                let (at, _) = of[(cy * w + cx) as usize];
                let (sx, sy) = (at as i32 % w * 2 + x - cx * 2, at as i32 / w * 2 + y - cy * 2);
                let inside = at != NOWHERE && sx >= 0 && sy >= 0 && sx < l.w && sy < l.h;
                inside.then(|| (sy * l.w + sx) as u32).filter(|s| ok[*s as usize])
            });
            let at = larger.unwrap_or_else(|| sources[random(i) as usize % sources.len()]);
            m.of[i as usize] = (at, 0);
        }
        let deep = sureness(&l);
        let coarsest = before.is_none();
        if coarsest {
            l.mean = l.means();
        }
        if !coarsest {
            vote(&mut l, &m, &deep);
        }
        let rounds = if coarsest { 14 } else { (2 + n as u32).min(6) };
        for round in 0..rounds {
            if round == 3 {
                l.mean.clear();
            }
            // The hole has changed, so how well they match has too.
            let again: Vec<u32> = m.targets.par_iter().map(|i| l.differ(*i, m.of[*i as usize].0, u32::MAX)).collect();
            m.targets.iter().zip(again).for_each(|(i, d)| m.of[*i as usize].1 = d);
            search(&l, &ok, &sources, &mut m, if coarsest { 4 } else { 2 }, coarsest || n > 1, round * 101 + n as u32);
            vote(&mut l, &m, &deep);
            let part = 4f32.powi((count - 1 - n) as i32) * (round + 1) as f32 / rounds as f32;
            if !tell(((done + part) / all).min(1.0)) {
                return Err("cancelled".into());
            }
        }
        done += 4f32.powi((count - 1 - n) as i32);
        if n == 0 {
            return Ok(l);
        }
        before = Some((l.w, l.h, m.of));
    }
    Err("no picture".into())
}

/// Separate holes, as left, top, right and bottom. Those near each other are one.
fn parts(hole: &[bool], w: usize, h: usize) -> Vec<[usize; 4]> {
    const CELL: usize = 16;
    let (cw, ch) = (w.div_ceil(CELL), h.div_ceil(CELL));
    let mut cells = vec![false; cw * ch];
    for (i, _) in hole.iter().enumerate().filter(|(_, h)| **h) {
        cells[i / w / CELL * cw + i % w / CELL] = true;
    }
    let mut all = Vec::new();
    for start in 0..cells.len() {
        if !cells[start] {
            continue;
        }
        let (mut open, mut area) = (vec![start], [w, h, 0, 0]);
        cells[start] = false;
        while let Some(i) = open.pop() {
            let (x, y) = (i % cw, i / cw);
            area = [
                area[0].min(x * CELL),
                area[1].min(y * CELL),
                area[2].max(((x + 1) * CELL).min(w)),
                area[3].max(((y + 1) * CELL).min(h)),
            ];
            for y in y.saturating_sub(1)..(y + 2).min(ch) {
                for x in x.saturating_sub(1)..(x + 2).min(cw) {
                    let j = y * cw + x;
                    if std::mem::take(&mut cells[j]) {
                        open.push(j);
                    }
                }
            }
        }
        all.push(area);
    }
    all
}

/// Fills the marked pixels of a picture. `tell` gets the part done, 0 to 1, and stops by returning false.
pub fn fill(
    px: &mut [Px],
    (w, h): (usize, usize),
    hole: &[bool],
    tell: &mut dyn FnMut(f32) -> bool,
) -> Result<(), String> {
    let parts = parts(hole, w, h);
    let size = |a: &[usize; 4]| ((a[2] - a[0]) * (a[3] - a[1])) as f32;
    let all: f32 = parts.iter().map(size).sum();
    let mut left = hole.to_vec();
    let mut done = 0.0;
    for part in &parts {
        // Likeness is looked for around it, as far as it is large.
        let around = (part[2] - part[0]).max(part[3] - part[1]).max(96);
        let (x0, y0) = (part[0].saturating_sub(around), part[1].saturating_sub(around));
        let (x1, y1) = ((part[2] + around).min(w), (part[3] + around).min(h));
        let (cw, ch) = (x1 - x0, y1 - y0);
        let from = |i: usize| (y0 + i / cw) * w + x0 + i % cw;
        let level = Level {
            w: cw as i32,
            h: ch as i32,
            px: (0..cw * ch).map(|i| px[from(i)]).collect(),
            hole: (0..cw * ch).map(|i| left[from(i)]).collect(),
            mean: Vec::new(),
        };
        let made = solve(level, &mut |p| tell((done + size(part) * p) / all))?;
        for i in 0..cw * ch {
            let (x, y) = (x0 + i % cw, y0 + i / cw);
            if left[from(i)] && (part[0]..part[2]).contains(&x) && (part[1]..part[3]).contains(&y) {
                px[from(i)] = made.px[i];
                left[from(i)] = false;
            }
        }
        done += size(part);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// How far the filled part is from what was there, on average.
    fn error(w: usize, h: usize, hole: [usize; 4], scene: impl Fn(usize, usize) -> Px) -> f32 {
        let real: Vec<Px> = (0..w * h).map(|i| scene(i % w, i / w)).collect();
        let inside = |i: usize| {
            let (x, y) = (i % w, i / w);
            x >= hole[0] && y >= hole[1] && x < hole[2] && y < hole[3]
        };
        let marked: Vec<bool> = (0..w * h).map(inside).collect();
        let mut px = real.clone();
        px.iter_mut().zip(&marked).filter(|(_, m)| **m).for_each(|(p, _)| *p = [255, 0, 255, 255]);
        fill(&mut px, (w, h), &marked, &mut |_| true).unwrap();
        assert!((0..w * h).all(|i| marked[i] || px[i] == real[i]), "the rest is unchanged");
        let off = |i: usize| (0..3).map(|c| px[i][c].abs_diff(real[i][c]) as f32).sum::<f32>() / 3.0;
        let count = marked.iter().filter(|m| **m).count() as f32;
        (0..w * h).filter(|i| marked[*i]).map(off).sum::<f32>() / count
    }

    #[test]
    fn backgrounds_come_back() {
        let sky = error(300, 200, [120, 60, 190, 130], |_, y| [60 + (y / 3) as u8, 120 + (y / 4) as u8, 220, 255]);
        let stripes =
            error(300, 200, [110, 70, 170, 120], |x, _| if x / 8 % 2 == 0 { [200, 60, 40, 255] } else { [230; 4] });
        let line =
            error(300, 200, [120, 70, 180, 130], |_, y| if y < 100 { [90, 160, 230, 255] } else { [70, 120, 50, 255] });
        println!("sky {sky} stripes {stripes} line {line}");
        assert!(sky < 3.0 && stripes < 8.0 && line < 3.0, "sky {sky} stripes {stripes} line {line}");
    }

    #[test]
    fn a_stop_and_an_impossible_hole() {
        let mut px = vec![[9, 9, 9, 255]; 100 * 100];
        let some: Vec<bool> = (0..10000).map(|i| (3000..5000).contains(&i)).collect();
        assert_eq!(fill(&mut px, (100, 100), &some, &mut |_| false).unwrap_err(), "cancelled");
        // Nothing is left to copy from, and nothing breaks.
        fill(&mut px, (100, 100), &vec![true; 10000], &mut |_| true).unwrap();
    }
}
