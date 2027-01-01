//! Takes a marked thing out of a picture, or out of a video whose camera stands still.
//!
//! In a picture its place is filled with similar parts of the rest. In a video what is behind it is taken
//! from the moments when it is elsewhere; only what is never seen is filled, once for the whole video, so
//! that it does not flicker.
use crate::fill::{fill, grown, Px};
use crate::{media, style, track};
use rayon::prelude::*;
use std::io::{Read, Write};
use std::path::Path;
use std::process::{Child, Stdio};
use studio_core::Wipe;
use tiny_skia::{FillRule, Paint, PathBuilder, Pixmap, Transform};

/// The thing to remove, in fractions of the whole picture.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Mark {
    /// Lines of a brush.
    pub strokes: Vec<Wipe>,
    /// Lines around it.
    pub loops: Vec<Vec<[f32; 2]>>,
}

impl Mark {
    fn cover(&self, w: usize, h: usize) -> Result<Vec<bool>, String> {
        let mut marked: Vec<bool> =
            style::left_by(&self.strokes, (w as u32, h as u32)).iter().map(|v| *v < 128).collect();
        let mut builder = PathBuilder::new();
        for line in self.loops.iter().filter(|l| l.len() > 2) {
            for (i, [x, y]) in line.iter().enumerate() {
                let (x, y) = (x * w as f32, y * h as f32);
                if i == 0 {
                    builder.move_to(x, y)
                } else {
                    builder.line_to(x, y)
                }
            }
            builder.close();
        }
        if let Some(path) = builder.finish() {
            let mut pix = Pixmap::new(w as u32, h as u32).ok_or("the picture is too large")?;
            pix.fill_path(&path, &Paint::default(), FillRule::Winding, Transform::identity(), None);
            marked.iter_mut().zip(pix.data().chunks(4)).for_each(|(m, px)| *m |= px[3] > 127);
        }
        // Its soft edges belong to it.
        let marked = grown(&marked, w, h, (w.max(h) / 250).max(2));
        match marked.iter().filter(|m| **m).count() {
            0 => Err("nothing was marked".into()),
            n if n > w * h * 7 / 10 => Err("too much is marked: leave some of the background around it".into()),
            _ => Ok(marked),
        }
    }
}

/// Writes the picture without what is marked to the PNG `out`.
pub fn picture(file: &Path, mark: &Mark, out: &Path, tell: &mut dyn FnMut(f32) -> bool) -> Result<(), String> {
    let text = |e: image::ImageError| e.to_string();
    let mut full = image::open(file).map_err(text)?.to_rgba8();
    let (w, h) = (full.width() as usize, full.height() as usize);
    let marked = mark.cover(w, h)?;
    fill(full.as_chunks_mut::<4>().0, (w, h), &marked, tell)?;
    std::fs::create_dir_all(out.parent().ok_or("no folder")?).map_err(|e| e.to_string())?;
    full.save(out).map_err(text)
}

/// Most bytes of frames that are held to find the background.
const ROOM: usize = 300_000_000;
/// Width of the picture in which the thing is told from the background.
const SEEN: usize = 480;
/// Seconds for which it is still looked for where it was going after it was lost.
const AFTER: f32 = 3.0;

/// Where the marked thing is in a frame, against where it was marked: its middle as fractions, and its size.
#[derive(Clone, Copy)]
struct Place {
    x: f32,
    y: f32,
    size: f32,
    /// Seen, rather than guessed from the way it went.
    sure: bool,
}

struct Way {
    spots: Vec<track::Spot>,
    /// Left, top, width and height of the mark.
    area: [f32; 4],
}

impl Way {
    fn at(&self, t: f32) -> Option<Place> {
        let Some((first, last)) = self.spots.first().zip(self.spots.last()) else {
            // It could not be followed, so it is taken to stay.
            let [x, y, w, h] = self.area;
            return Some(Place { x: x + w / 2.0, y: y + h / 2.0, size: 1.0, sure: true });
        };
        let of = |s: &track::Spot, sure| Place { x: s.x, y: s.y, size: s.size, sure };
        let i = self.spots.partition_point(|s| s.t < t);
        let near = [i.checked_sub(1), Some(i)].into_iter().flatten().filter_map(|i| self.spots.get(i));
        let near = near.min_by(|a, b| (a.t - t).abs().total_cmp(&(b.t - t).abs()))?;
        if (near.t - t).abs() < 0.07 {
            return Some(of(near, true));
        }
        if t > first.t && t < last.t {
            return Some(of(near, false));
        }
        // It goes on as it went, for a second.
        let (end, other) = if t < first.t {
            (first, self.spots.get(8).unwrap_or(last))
        } else {
            (last, self.spots.get(self.spots.len().saturating_sub(9)).unwrap_or(first))
        };
        let gone = t - end.t;
        if gone.abs() > AFTER {
            return None;
        }
        let long = end.t - other.t;
        let speed = if long.abs() < 1e-3 { (0.0, 0.0) } else { ((end.x - other.x) / long, (end.y - other.y) / long) };
        let gone = gone.clamp(-1.0, 1.0);
        Some(Place { x: end.x + speed.0 * gone, y: end.y + speed.1 * gone, size: end.size, sure: false })
    }

    /// Whether a place in the picture is within the box around the thing, `wide` times as large.
    fn covers(&self, p: Place, x: f32, y: f32, wide: f32) -> bool {
        let half = (self.area[2] / 2.0 * p.size * wide + 0.01, self.area[3] / 2.0 * p.size * wide + 0.01);
        (x - p.x).abs() < half.0 && (y - p.y).abs() < half.1
    }

    /// The place at the marked moment that is the same part of the thing.
    fn back(&self, p: Place, x: f32, y: f32) -> (f32, f32) {
        let [left, top, w, h] = self.area;
        ((x - p.x) / p.size + left + w / 2.0, (y - p.y) / p.size + top + h / 2.0)
    }
}

/// A frame as three pictures, one after another: brightness and two of colour.
type Frame = Vec<u8>;

/// A part of a video file, and the size in which its frames are read.
pub(crate) struct Clip<'a> {
    pub file: &'a Path,
    pub from: f32,
    pub length: f32,
    pub w: usize,
    pub h: usize,
}

impl Clip<'_> {
    fn reader(&self, from: f32, length: f32, filter: &str) -> Result<Child, String> {
        media::tool("ffmpeg")
            .args(["-v", "quiet", "-nostdin", "-protocol_whitelist", "file,pipe"])
            .args(["-ss", &from.to_string(), "-t", &length.to_string(), "-i"])
            .arg(media::input(self.file))
            .args(["-an", "-vf", &format!("{filter},scale={}:{}", self.w, self.h)])
            .args(["-f", "rawvideo", "-pix_fmt", "yuv444p", "pipe:1"])
            .stdout(Stdio::piped())
            .spawn()
            .map_err(|e| format!("video needs ffmpeg installed ({e})"))
    }

    fn frames(
        &self,
        from: f32,
        length: f32,
        filter: &str,
        tell: &mut dyn FnMut(usize) -> bool,
    ) -> Result<Vec<Frame>, String> {
        let mut child = self.reader(from, length, filter)?;
        let mut out = child.stdout.take().ok_or("no video output")?;
        let mut all = Vec::new();
        let mut going = true;
        let mut data = vec![0; self.w * self.h * 3];
        while going && out.read_exact(&mut data).is_ok() {
            all.push(data.clone());
            going = tell(all.len());
        }
        stop(&mut child);
        if !going {
            return Err("cancelled".into());
        }
        if all.is_empty() {
            return Err("the video has no frame here".into());
        }
        Ok(all)
    }
}

fn stop(c: &mut Child) {
    let _ = c.kill();
    let _ = c.wait();
}

/// Brightness in squares of `cell` pixels.
fn smaller(plane: &[u8], (w, h): (usize, usize), cell: usize) -> (usize, usize, Vec<f32>) {
    let (sw, sh) = (w / cell, h / cell);
    let one = |i: usize| {
        let (x, y) = (i % sw * cell, i / sw * cell);
        let sum: u32 = (0..cell).flat_map(|dy| &plane[(y + dy) * w + x..][..cell]).map(|v| *v as u32).sum();
        sum as f32 / (cell * cell) as f32
    };
    (sw, sh, (0..sw * sh).into_par_iter().map(one).collect())
}

/// Whether the picture itself moves between frames: how far, as a part of its width, most places went.
fn camera_moves(clip: &Clip, here: &Frame, others: &[(f32, &Frame)], path: &Way) -> bool {
    const B: usize = 12;
    const FAR: i32 = 6;
    let size = (clip.w, clip.h);
    let whole = clip.w * clip.h;
    let cell = (clip.w.max(clip.h) / 640).max(1);
    let (w, h, now) = smaller(&here[..whole], size, cell);
    let margin = FAR as usize + 1;
    // Places with detail in both directions, spread over the picture.
    let mut blocks = Vec::new();
    for y in (margin..h.saturating_sub(B + margin)).step_by(B * 2) {
        for x in (margin..w.saturating_sub(B + margin)).step_by(B * 2) {
            let (mut across, mut down) = (0.0, 0.0);
            for i in 0..B * B {
                let at = (y + i / B) * w + x + i % B;
                across += (now[at + 1] - now[at]).abs();
                down += (now[at + w] - now[at]).abs();
            }
            let detail = across.min(down) / (B * B) as f32;
            if detail > 1.5 {
                blocks.push((detail, x, y));
            }
        }
    }
    blocks.sort_by(|a, b| b.0.total_cmp(&a.0));
    blocks.truncate(160);
    let moved = |(t, frame): &(f32, &Frame)| {
        let (_, _, then) = smaller(&frame[..whole], size, cell);
        let place = path.at(*t);
        let off = |&(_, x, y): &(f32, usize, usize)| {
            let (px, py) = ((x + B / 2) as f32 / w as f32, (y + B / 2) as f32 / h as f32);
            let marked = place.is_some_and(|p| path.covers(p, px, py, 1.4));
            let start = Place {
                x: path.area[0] + path.area[2] / 2.0,
                y: path.area[1] + path.area[3] / 2.0,
                size: 1.0,
                sure: true,
            };
            if marked || path.covers(start, px, py, 1.4) {
                return None;
            }
            let differ = |dx: i32, dy: i32| {
                let at = |i: usize| ((y + i / B) as i32 + dy) as usize * w + ((x + i % B) as i32 + dx) as usize;
                (0..B * B).map(|i| (then[at(i)] - now[(y + i / B) * w + x + i % B]).abs()).sum::<f32>()
            };
            let all = (-FAR..=FAR).flat_map(|dy| (-FAR..=FAR).map(move |dx| (dx, dy)));
            let (d, dx, dy) = all.map(|(dx, dy)| (differ(dx, dy), dx, dy)).min_by(|a, b| a.0.total_cmp(&b.0))?;
            // It went nowhere if staying is not much worse, as noise alone makes some other place a little better. If nothing is alike, it went further.
            let stays = differ(0, 0);
            Some(if stays < d * 1.4 + 60.0 {
                0.0
            } else if d > (B * B) as f32 * 14.0 {
                FAR as f32 * 2.0
            } else {
                (dx as f32).hypot(dy as f32)
            })
        };
        let mut far: Vec<f32> = blocks.iter().filter_map(off).collect();
        far.sort_by(f32::total_cmp);
        // Too little to tell from counts as still.
        far.len() >= 8 && far[far.len() / 2] >= 1.0
    };
    let moving = others.par_iter().filter(|o| moved(o)).count();
    moving * 5 > others.len()
}

/// What is behind the thing, and where that was never seen.
fn background(
    clip: &Clip,
    samples: &[(f32, Frame)],
    here: &(f32, Frame),
    marked: &[bool],
    path: &Way,
) -> (Frame, Vec<bool>) {
    let (w, h) = (clip.w, clip.h);
    let whole = w * h;
    let all: Vec<&(f32, Frame)> = samples.iter().chain([here]).collect();
    let places: Vec<Option<Place>> = all.iter().map(|s| path.at(s.0)).collect();
    // After it was lost it is taken to be gone only if it was on its way out, and the picture changed there.
    let inside: Vec<usize> = (0..whole).filter(|i| marked[*i]).step_by(7).collect();
    let gone: Vec<bool> = all
        .iter()
        .zip(&places)
        .map(|((_, frame), place)| {
            let out = match place {
                Some(p) => !(0.03..0.97).contains(&p.x) || !(0.03..0.97).contains(&p.y),
                None => true,
            };
            let differ = inside.iter().filter(|i| frame[**i].abs_diff(here.1[**i]) > 10).count();
            out && differ * 10 > inside.len() * 4
        })
        .collect();
    let mut plate = vec![0u8; whole * 3];
    let mut never = vec![false; whole];
    let rows: Vec<(Vec<u8>, Vec<bool>)> = (0..h)
        .into_par_iter()
        .map(|y| {
            let mut line = vec![0u8; w * 3];
            let mut hidden = vec![false; w];
            let (mut clear, mut near, mut values) = (Vec::new(), Vec::new(), Vec::new());
            for x in 0..w {
                let i = y * w + x;
                let (fx, fy) = ((x as f32 + 0.5) / w as f32, (y as f32 + 0.5) / h as f32);
                clear.clear();
                near.clear();
                for (n, place) in places.iter().enumerate() {
                    match place {
                        Some(p) if p.sure => {
                            if !path.covers(*p, fx, fy, 1.35) {
                                clear.push(n);
                            } else {
                                let (bx, by) = path.back(*p, fx, fy);
                                let (bx, by) = ((bx * w as f32) as i32, (by * h as f32) as i32);
                                let on = bx >= 0 && by >= 0 && bx < w as i32 && by < h as i32;
                                if !(on && marked[by as usize * w + bx as usize]) {
                                    near.push(n);
                                }
                            }
                        }
                        _ if gone[n] => clear.push(n),
                        _ => {}
                    }
                }
                let least = if marked[i] { 3.min(all.len() - 1) } else { 1 };
                let from = if clear.len() >= least.max(3) {
                    &clear
                } else {
                    clear.extend_from_slice(&near);
                    &clear
                };
                if from.len() < least.max(1) {
                    hidden[x] = true;
                    (0..3).for_each(|c| line[c * w + x] = here.1[c * whole + i]);
                    continue;
                }
                for c in 0..3 {
                    values.clear();
                    values.extend(from.iter().map(|n| all[*n].1[c * whole + i]));
                    let half = values.len() / 2;
                    line[c * w + x] = *values.select_nth_unstable(half).1;
                }
            }
            (line, hidden)
        })
        .collect();
    for (y, (line, hidden)) in rows.into_iter().enumerate() {
        for c in 0..3 {
            plate[c * whole + y * w..][..w].copy_from_slice(&line[c * w..][..w]);
        }
        never[y * w..][..w].copy_from_slice(&hidden);
    }
    (plate, never)
}

/// The frames in turn, with the thing painted over.
struct Cover<'a> {
    clip: &'a Clip<'a>,
    path: &'a Way,
    plate: &'a Frame,
    /// Pixels along each side of a cell, and how many cells there are.
    cell: usize,
    gw: usize,
    gh: usize,
    /// By cell: marked, and never seen without the thing.
    marked: Vec<bool>,
    never: Vec<bool>,
}

impl<'a> Cover<'a> {
    fn new(clip: &'a Clip, path: &'a Way, plate: &'a Frame, marked: &[bool], never: &[bool]) -> Self {
        let cell = clip.w.max(clip.h).div_ceil(SEEN).max(2);
        let (gw, gh) = (clip.w.div_ceil(cell), clip.h.div_ceil(cell));
        let cells = |of: &[bool]| {
            let mut all = vec![false; gw * gh];
            for (i, _) in of.iter().enumerate().filter(|(_, m)| **m) {
                all[i / clip.w / cell * gw + i % clip.w / cell] = true;
            }
            all
        };
        Self { clip, path, plate, cell, gw, gh, marked: cells(marked), never: cells(never) }
    }

    /// How much each cell differs from the background, after the change of light in the whole picture is
    /// taken out, and that change.
    fn change(&self, frame: &Frame) -> (Vec<f32>, [i32; 3]) {
        let (w, h, whole) = (self.clip.w, self.clip.h, self.clip.w * self.clip.h);
        let mut light = [0; 3];
        for (c, light) in light.iter_mut().enumerate() {
            let step = (whole / 20_000).max(1) | 1;
            let mut all: Vec<i32> = (0..whole)
                .step_by(step)
                .map(|i| frame[c * whole + i] as i32 - self.plate[c * whole + i] as i32)
                .collect();
            let half = all.len() / 2;
            *light = *all.select_nth_unstable(half).1;
            // More than this is no change of light.
            if light.abs() > 24 {
                *light = 0;
            }
        }
        let one = |i: usize| {
            let (x0, y0) = (i % self.gw * self.cell, i / self.gw * self.cell);
            let (x1, y1) = ((x0 + self.cell).min(w), (y0 + self.cell).min(h));
            let mut most = 0.0f32;
            for (c, light) in light.iter().enumerate() {
                let mut sum = 0;
                for y in y0..y1 {
                    let at = c * whole + y * w;
                    for (a, b) in frame[at + x0..at + x1].iter().zip(&self.plate[at + x0..at + x1]) {
                        sum += (*a as i32 - *b as i32 - light).unsigned_abs();
                    }
                }
                // Colour differs less than brightness does.
                let k = if c == 0 { 1.0 } else { 1.6 };
                most = most.max(sum as f32 * k / ((x1 - x0) * (y1 - y0)) as f32);
            }
            most
        };
        ((0..self.gw * self.gh).into_par_iter().map(one).collect(), light)
    }

    /// The cells to paint over at second `t`.
    fn region(&self, t: f32, change: &[f32]) -> Vec<bool> {
        let (gw, gh) = (self.gw, self.gh);
        let mut noise: Vec<f32> = change.to_vec();
        let half = noise.len() / 2;
        let least = (*noise.select_nth_unstable_by(half, f32::total_cmp).1 * 3.0).clamp(7.0, 30.0);
        let mut region = vec![false; gw * gh];
        let Some(place) = self.path.at(t) else { return region };
        let at = |i: usize| {
            let cell = self.cell as f32;
            (((i % gw) as f32 + 0.5) * cell / self.clip.w as f32, ((i / gw) as f32 + 0.5) * cell / self.clip.h as f32)
        };
        let mut open = Vec::new();
        for (i, on) in region.iter_mut().enumerate() {
            let (x, y) = at(i);
            let start = if place.sure {
                let (x, y) = self.path.back(place, x, y);
                let (x, y) = (x * self.clip.w as f32 / self.cell as f32, y * self.clip.h as f32 / self.cell as f32);
                x >= 0.0 && y >= 0.0 && x < gw as f32 && y < gh as f32 && self.marked[y as usize * gw + x as usize]
            } else {
                change[i] > least && self.path.covers(place, x, y, 1.3)
            };
            if start {
                *on = true;
                open.push(i);
            }
        }
        // What is joined to it and is not background belongs to it: an arm, or its shadow.
        while let Some(i) = open.pop() {
            let (x, y) = (i % gw, i / gw);
            for y in y.saturating_sub(1)..(y + 2).min(gh) {
                for x in x.saturating_sub(1)..(x + 2).min(gw) {
                    let j = y * gw + x;
                    let (fx, fy) = at(j);
                    if !region[j] && change[j] > least && self.path.covers(place, fx, fy, 2.4) {
                        region[j] = true;
                        open.push(j);
                    }
                }
            }
        }
        region
    }

    fn paint(&self, t: f32, frame: &mut Frame) {
        let (w, whole, gw, gh) = (self.clip.w, self.clip.w * self.clip.h, self.gw, self.gh);
        let (change, light) = self.change(frame);
        let mut region = self.region(t, &change);
        region.iter_mut().zip(&self.never).for_each(|(r, n)| *r |= n);
        let region = grown(&region, gw, gh, 2);
        // Soft over one cell on each side, and whole inside.
        let soft: Vec<f32> = (0..gw * gh)
            .map(|i| {
                let (x, y) = (i % gw, i / gw);
                let (ys, xs) = (y.saturating_sub(1)..(y + 2).min(gh), x.saturating_sub(1)..(x + 2).min(gw));
                let all = (ys.len() * xs.len()) as f32;
                ys.flat_map(|y| xs.clone().map(move |x| y * gw + x)).filter(|i| region[*i]).count() as f32 / all
            })
            .collect();
        let cell = self.cell as f32;
        frame.par_chunks_mut(w).enumerate().for_each(|(row, line)| {
            let (c, y) = (row * w / whole, row % self.clip.h);
            let gy = ((y as f32 + 0.5) / cell - 0.5).clamp(0.0, (gh - 1) as f32);
            let (j, fy) = (gy as usize, gy.fract());
            let (up, down) = (&soft[j * gw..][..gw], &soft[(j + 1).min(gh - 1) * gw..][..gw]);
            if up.iter().chain(down).all(|v| *v == 0.0) {
                return;
            }
            let plate = &self.plate[row * w..][..w];
            for (x, (px, back)) in line.iter_mut().zip(plate).enumerate() {
                let gx = ((x as f32 + 0.5) / cell - 0.5).clamp(0.0, (gw - 1) as f32);
                let (i, fx) = (gx as usize, gx.fract());
                let k = (i + 1).min(gw - 1);
                let a = (up[i] * (1.0 - fx) + up[k] * fx) * (1.0 - fy) + (down[i] * (1.0 - fx) + down[k] * fx) * fy;
                if a > 0.0 {
                    let back = *back as f32 + light[c] as f32;
                    *px = (*px as f32 * (1.0 - a) + back * a).round().clamp(0.0, 255.0) as u8;
                }
            }
        });
    }
}

/// Writes seconds `from` to `to` of a video to the MP4 `out` without what is marked in it at second `at`.
/// The camera must stand still. `tell` gets the part done, 0 to 1, and stops the work by returning false.
pub fn video(
    file: &Path,
    (from, to): (f32, f32),
    at: f32,
    mark: &Mark,
    out: &Path,
    tell: &mut dyn FnMut(f32) -> bool,
) -> Result<(), String> {
    let info = media::probe(file)?;
    if info.width == 0 || info.height == 0 {
        return Err("no usable picture in this video".into());
    }
    // H.264 needs even sides.
    let (w, h) = ((info.width as usize / 2 * 2).max(16), (info.height as usize / 2 * 2).max(16));
    let clip = Clip { file, from, length: to - from, w, h };
    let marked = mark.cover(w, h)?;
    let mut area = [w, h, 0, 0];
    for (i, _) in marked.iter().enumerate().filter(|(_, m)| **m) {
        let (x, y) = (i % w, i / w);
        area = [area[0].min(x), area[1].min(y), area[2].max(x + 1), area[3].max(y + 1)];
    }
    let [x0, y0, x1, y1] = area;
    let part = |v: usize, of: usize| v as f32 / of as f32;
    let area = [part(x0, w), part(y0, h), part(x1 - x0, w), part(y1 - y0, h)];

    let here = one_frame(&clip, at)?;
    let count = (ROOM / (w * h * 3)).clamp(5, 32).min(((to - from) * 8.0) as usize + 3);
    let rate = count as f32 / clip.length;
    let taken =
        clip.frames(from, clip.length, &format!("fps={rate}"), &mut |n| tell(0.15 * part(n, count).min(1.0)))?;
    let samples: Vec<(f32, Frame)> = taken.into_iter().enumerate().map(|(i, f)| (from + i as f32 / rate, f)).collect();
    let spots = match track::follow(file, (from, to), at, area, &mut |p| tell(0.15 + 0.2 * p)) {
        Ok(spots) => spots,
        // It has too little detail to be followed, so it is taken to stay where it is.
        Err(e) if e.contains("nothing to hold on") || e.contains("too small") => Vec::new(),
        Err(e) => return Err(e),
    };
    let path = Way { spots, area };
    let others: Vec<(f32, &Frame)> = samples.iter().map(|s| (s.0, &s.1)).collect();
    if camera_moves(&clip, &here, &others, &path) {
        return Err("the camera moves in this clip: a thing can be removed only where the camera stands still".into());
    }
    drop(others);
    let here = (at, here);
    let (mut plate, never) = background(&clip, &samples, &here, &marked, &path);
    drop(samples);
    if never.contains(&true) {
        let whole = w * h;
        let mut px: Vec<Px> = (0..whole).map(|i| [plate[i], plate[whole + i], plate[2 * whole + i], 255]).collect();
        // A little wider, as what is beside it may hold some of its edge.
        let hole = grown(&never, w, h, (w.max(h) / 400).max(1));
        fill(&mut px, (w, h), &hole, &mut |p| tell(0.35 + 0.15 * p))?;
        for (i, px) in px.iter().enumerate().filter(|(i, _)| hole[*i]) {
            (0..3).for_each(|c| plate[c * whole + i] = px[c]);
        }
    }
    let cover = Cover::new(&clip, &path, &plate, &marked, &never);
    write_frames(&clip, out, (w, h), &mut |p| tell(0.5 + 0.5 * p), &mut |t, frame, _| {
        cover.paint(t, frame);
        Ok(())
    })
}

fn one_frame(clip: &Clip, at: f32) -> Result<Frame, String> {
    let mut child = clip.reader((at - 0.001).max(0.0), 1.0, "null")?;
    let mut data = vec![0; clip.w * clip.h * 3];
    let read = child.stdout.take().ok_or("no video output")?.read_exact(&mut data);
    stop(&mut child);
    read.map(|()| data).map_err(|_| "the video has no frame here".into())
}

/// Changes one frame at a moment of the file. The last argument tells how much of this frame is done and
/// whether to go on.
type Change<'a> = &'a mut dyn FnMut(f32, &mut Frame, &mut dyn FnMut(f32) -> bool) -> Result<(), String>;

/// Writes a clip with every frame changed, which then have the size `large`, and with its sound.
pub(crate) fn write_frames(
    clip: &Clip,
    out: &Path,
    large: (usize, usize),
    tell: &mut dyn FnMut(f32) -> bool,
    change: Change,
) -> Result<(), String> {
    std::fs::create_dir_all(out.parent().ok_or("no folder")?).map_err(|e| e.to_string())?;
    let part = out.with_extension("part.mp4");
    let look = media::look(clip.file);
    let mut reader = clip.reader(clip.from, clip.length, &format!("fps={}", look.rate))?;
    let mut c = media::tool("ffmpeg");
    c.args(["-v", "quiet", "-y", "-f", "rawvideo", "-pix_fmt", "yuv444p", "-s", &format!("{}x{}", large.0, large.1)])
        .args(["-r", &look.rate, "-i", "pipe:0", "-protocol_whitelist", "file,pipe"])
        .args(["-ss", &clip.from.to_string(), "-t", &clip.length.to_string(), "-i"])
        .arg(media::input(clip.file))
        .args(["-map", "0:v", "-map", "1:a?", "-c:v", "libx264", "-preset", "fast", "-crf", "17"])
        .args(["-pix_fmt", "yuv420p", "-c:a", "aac", "-b:a", "192k"]);
    for (name, value) in look.colors {
        c.args([name, &value]);
    }
    let writer = c.arg(media::input(&part)).stdin(Stdio::piped()).spawn();
    let mut writer = match writer {
        Ok(w) => w,
        Err(e) => {
            stop(&mut reader);
            return Err(format!("video needs ffmpeg installed ({e})"));
        }
    };
    let rate = look.fps;
    let total = (clip.length * rate).max(1.0);
    let result = (|| {
        let mut frames = reader.stdout.take().ok_or("no video output")?;
        let mut to = writer.stdin.take().ok_or("no input")?;
        let size = clip.w * clip.h * 3;
        let mut frame = vec![0; size];
        let mut done = 0;
        while {
            frame.resize(size, 0);
            frames.read_exact(&mut frame).is_ok()
        } {
            let part = |p: f32| ((done as f32 + p) / total).min(1.0);
            change(clip.from + done as f32 / rate, &mut frame, &mut |p| tell(part(p)))?;
            to.write_all(&frame).map_err(|e| e.to_string())?;
            done += 1;
            if !tell((done as f32 / total).min(1.0)) {
                return Err("cancelled".to_string());
            }
        }
        if done == 0 {
            Err("the video has no frame here".into())
        } else {
            Ok(())
        }
    })();
    stop(&mut reader);
    // Its input has ended, so it stops by itself.
    let ended = writer.wait();
    let result = result.and_then(|()| match ended {
        Ok(s) if s.success() => std::fs::rename(&part, out).map_err(|e| e.to_string()),
        _ => Err("ffmpeg could not write the video".into()),
    });
    media::discard(&part);
    result
}
