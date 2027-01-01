//! Makes a small picture or video larger and clearer. What is added is guessed from what such things
//! usually look like, so it is never more than likely.
//!
//! The model is realesr-general-x4v3 of Real-ESRGAN (BSD 3-Clause), in the version that keeps the grain of
//! the original, converted to ONNX without its last step, which is done here. It runs on this computer.
use crate::media;
use crate::remove::{write_frames, Clip};
use rayon::prelude::*;
use rten::Model;
use rten_tensor::prelude::*;
use rten_tensor::NdTensor;
use std::path::Path;
use std::sync::OnceLock;
use std::time::Instant;

static MODEL: &[u8] = include_bytes!("../../../assets/enlarge.onnx");
/// What the model makes of each pixel: a square with sides of this many.
const TIMES: usize = 4;
/// The picture is worked on in squares with sides up to this, and so much more around each that no edge shows.
const TILE: usize = 400;
const AROUND: usize = 16;
/// Most pixels of a result, which is also what the program opens.
pub const MOST_PIXELS: u64 = 50_000_000;
/// Longest side of an enlarged video.
const LONGEST: u32 = 3840;
/// A video that would take longer is not begun.
const MOST_SECONDS: f32 = 2.0 * 3600.0;
/// How much of the result is the model's, and the rest plain enlargement, which keeps fine textures.
const SHARE: f32 = 0.75;

type Rgb = [f32; 3];

/// How a picture is enlarged.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Way {
    /// 2 or 4 times as wide and high.
    pub by: u32,
    /// Takes the marks of strong compression away, and with them some of the fine texture.
    pub clean: bool,
}

fn model() -> Result<&'static Model, String> {
    static LOADED: OnceLock<Result<Model, String>> = OnceLock::new();
    LOADED.get_or_init(|| Model::load_static_slice(MODEL).map_err(|e| e.to_string())).as_ref().map_err(|e| e.clone())
}

/// Whether a picture of this size can be made `by` times as wide and high.
pub fn fits(w: u32, h: u32, by: u32, video: bool) -> bool {
    let (w, h) = (w as u64 * by as u64, h as u64 * by as u64);
    w > 0 && h > 0 && w * h <= MOST_PIXELS && (!video || w.max(h) <= LONGEST as u64)
}

/// How many pixels of a picture are done in a second on this computer. Takes a moment the first time.
pub fn speed() -> Result<f32, String> {
    static FOUND: OnceLock<Result<f32, String>> = OnceLock::new();
    let measure = || {
        let side = 200;
        let grey = |x: usize, y: usize| [((x * 7 + y * 3) % 11) as f32 / 11.0; 3];
        let run = || square(&grey, (side, side), Way { by: 2, clean: false }, &mut |_| ());
        // The first time the model is read too.
        run()?;
        let start = Instant::now();
        run()?;
        Ok((side * side) as f32 / start.elapsed().as_secs_f32().max(1e-4))
    };
    FOUND.get_or_init(measure).clone()
}

/// Frames in a second of a video file.
pub fn rate(file: &Path) -> f32 {
    media::look(file).fps
}

/// Whether work of this many seconds is begun.
pub fn worth(seconds: f32) -> bool {
    seconds <= MOST_SECONDS
}

/// Seconds that `frames` pictures of this size take, by a measured speed.
pub fn seconds(speed: f32, w: u32, h: u32, frames: f32) -> f32 {
    w as f32 * h as f32 * frames / speed.max(1.0)
}

/// Weights of the four pixels around each place between two, for a smooth curve through them.
fn between(by: usize) -> Vec<(isize, [f32; 4])> {
    let cubic = |x: f32| {
        let x = x.abs();
        if x < 1.0 {
            (1.5 * x - 2.5) * x * x + 1.0
        } else if x < 2.0 {
            ((-0.5 * x + 2.5) * x - 4.0) * x + 2.0
        } else {
            0.0
        }
    };
    (0..by)
        .map(|i| {
            let at = (i as f32 + 0.5) / by as f32 - 0.5;
            let first = at.floor() as isize - 1;
            (first, [0, 1, 2, 3].map(|k| cubic(at - (first + k) as f32)))
        })
        .collect()
}

/// `by` times as large, smoothly. `w` is the width of the picture.
fn smooth<const N: usize>(px: &[[f32; N]], w: usize, by: usize) -> Vec<[f32; N]> {
    let h = px.len() / w;
    let weights = between(by);
    let add = |from: &dyn Fn(usize) -> [f32; N], i: usize, most: usize| {
        let (first, k) = &weights[i % by];
        let mut sum = [0.0; N];
        for (n, k) in k.iter().enumerate() {
            let at = ((i / by) as isize + first + n as isize).clamp(0, most as isize - 1) as usize;
            let v = from(at);
            (0..N).for_each(|c| sum[c] += v[c] * k);
        }
        sum
    };
    let mut wide = vec![[0.0; N]; w * by * h];
    wide.par_chunks_mut(w * by).zip(px.par_chunks(w)).for_each(|(out, row)| {
        out.iter_mut().enumerate().for_each(|(x, o)| *o = add(&|at| row[at], x, w));
    });
    let mut out = vec![[0.0; N]; w * by * h * by];
    out.par_chunks_mut(w * by).enumerate().for_each(|(y, row)| {
        row.iter_mut().enumerate().for_each(|(x, o)| *o = add(&|at| wide[at * w * by + x], y, h));
    });
    out
}

/// One enlarged square of a picture, `w` by `h` pixels, handed to `put` as rows. `px` is asked for the pixels
/// around it too, and counts from the corner of those.
fn square(
    px: &(dyn Fn(usize, usize) -> Rgb + Sync),
    (w, h): (usize, usize),
    way: Way,
    put: &mut dyn FnMut(&[Rgb]),
) -> Result<(), String> {
    let by = way.by as usize;
    let (tw, th) = (w + 2 * AROUND, h + 2 * AROUND);
    let small: Vec<Rgb> = (0..tw * th).map(|i| px(i % tw, i / tw)).collect();
    let input = NdTensor::from_fn([1, 3, th, tw], |[_, c, y, x]| small[y * tw + x][c]);
    let out = model()?.run_one(input.view().into(), None).map_err(|e| e.to_string())?;
    let out: NdTensor<f32, 4> = out.try_into().map_err(|_| "the model gave an unknown answer")?;
    let out = out.to_contiguous();
    let out = out.data();
    // Each pixel's sixteen parts follow each other by colour; what the model finds is added to the pixel.
    let plane = tw * th;
    let step = TIMES / by;
    let wide = tw * by;
    let mut large = vec![[0.0; 3]; wide * th * by];
    large.par_chunks_mut(wide).enumerate().for_each(|(y, row)| {
        for (x, o) in row.iter_mut().enumerate() {
            let at = (y / by) * tw + x / by;
            for (c, o) in o.iter_mut().enumerate() {
                let mut sum = 0.0;
                for (dy, dx) in (0..step).flat_map(|dy| (0..step).map(move |dx| (dy, dx))) {
                    let part = (y % by * step + dy) * TIMES + x % by * step + dx;
                    sum += out[(c * TIMES * TIMES + part) * plane + at];
                }
                *o = (small[at][c] + sum / (step * step) as f32).clamp(0.0, 1.0);
            }
        }
    });
    if way.clean {
        for y in AROUND * by..(AROUND + h) * by {
            put(&large[y * wide + AROUND * by..][..w * by]);
        }
        return Ok(());
    }
    // Made small again it has to be the picture that it came from: what differs is put right.
    let parts = (by * by) as f32;
    let missing: Vec<Rgb> = (0..plane)
        .into_par_iter()
        .map(|i| {
            let (x, y) = (i % tw * by, i / tw * by);
            let mut sum = [0.0; 3];
            for n in 0..by * by {
                let v = large[(y + n / by) * wide + x + n % by];
                (0..3).for_each(|c| sum[c] += v[c] / parts);
            }
            [0, 1, 2].map(|c| small[i][c] - SHARE * sum[c])
        })
        .collect();
    let rest = smooth(&missing, tw, by);
    let mut row = vec![[0.0; 3]; w * by];
    for y in AROUND * by..(AROUND + h) * by {
        for (x, o) in row.iter_mut().enumerate() {
            let at = y * wide + AROUND * by + x;
            *o = [0, 1, 2].map(|c| (SHARE * large[at][c] + rest[at][c]).clamp(0.0, 1.0));
        }
        put(&row);
    }
    Ok(())
}

/// Enlarges a whole picture of `w` by `h` pixels. `put` gets the place of each finished row and the row.
fn enlarge(
    (w, h): (usize, usize),
    way: Way,
    px: &(dyn Fn(usize, usize) -> Rgb + Sync),
    put: &mut dyn FnMut(usize, usize, &[Rgb]),
    tell: &mut dyn FnMut(f32) -> bool,
) -> Result<(), String> {
    let by = way.by as usize;
    // Parts of nearly the same length.
    let parts = |side: usize| {
        let n = side.div_ceil(TILE);
        (0..n).map(move |i| (i * side / n, (i + 1) * side / n - i * side / n))
    };
    let mut done = 0;
    for (top, th) in parts(h) {
        for (left, tw) in parts(w) {
            // Beyond the picture its edge goes on.
            let from = |x: usize, y: usize| {
                let inside = |at: usize, v: usize, side: usize| (at + v).saturating_sub(AROUND).min(side - 1);
                px(inside(left, x, w), inside(top, y, h))
            };
            let mut y = top * by;
            square(&from, (tw, th), way, &mut |row| {
                put(left * by, y, row);
                y += 1;
            })?;
            done += tw * th;
            if !tell(done as f32 / (w * h) as f32) {
                return Err("cancelled".into());
            }
        }
    }
    Ok(())
}

/// Writes the enlarged picture to the PNG `out`.
pub fn picture(file: &Path, way: Way, out: &Path, tell: &mut dyn FnMut(f32) -> bool) -> Result<(), String> {
    let text = |e: image::ImageError| e.to_string();
    let (w, h) = image::image_dimensions(file).map_err(text)?;
    if !fits(w, h, way.by, false) {
        return Err("the picture is too large to enlarge".into());
    }
    let mut full = image::open(file).map_err(text)?.to_rgba8();
    let clear = full.pixels().any(|p| p[3] < 255);
    if clear {
        under_edges(&mut full);
    }
    let (sw, sh, by) = (w as usize, h as usize, way.by as usize);
    let mut large = image::RgbaImage::from_pixel(w * by as u32, h * by as u32, image::Rgba([255; 4]));
    let raw = full.as_raw();
    let px = |x: usize, y: usize| {
        let at = (y * sw + x) * 4;
        [raw[at], raw[at + 1], raw[at + 2]].map(|v| v as f32 / 255.0)
    };
    let wide = sw * by * 4;
    let put = &mut |x: usize, y: usize, row: &[Rgb]| {
        let to = &mut large.as_mut()[y * wide + x * 4..];
        for (to, v) in to.as_chunks_mut::<4>().0.iter_mut().zip(row) {
            (0..3).for_each(|c| to[c] = (v[c] * 255.0).round() as u8);
        }
    };
    enlarge((sw, sh), way, &px, put, &mut |p| tell(p * 0.95))?;
    if clear {
        let alpha: Vec<[f32; 1]> = full.pixels().map(|p| [p[3] as f32]).collect();
        let alpha = smooth(&alpha, sw, by);
        large.pixels_mut().zip(alpha).for_each(|(p, a)| p[3] = a[0].round().clamp(0.0, 255.0) as u8);
    }
    std::fs::create_dir_all(out.parent().ok_or("no folder")?).map_err(|e| e.to_string())?;
    large.save(out).map_err(text)
}

/// Gives clear pixels beside visible ones their colour, so that no dark line shows around an edge.
fn under_edges(full: &mut image::RgbaImage) {
    let (w, h) = (full.width() as i32, full.height() as i32);
    let mut known: Vec<bool> = full.pixels().map(|p| p[3] > 0).collect();
    for _ in 0..4 {
        let before = known.clone();
        let colors = full.clone();
        for (i, known) in known.iter_mut().enumerate().filter(|(i, _)| !before[*i]) {
            let (x, y) = (i as i32 % w, i as i32 / w);
            let mut sum = [0u32; 4];
            for (nx, ny) in (-1..=1).flat_map(|dy| (-1..=1).map(move |dx| (x + dx, y + dy))) {
                if (0..w).contains(&nx) && (0..h).contains(&ny) && before[(ny * w + nx) as usize] {
                    let p = colors.get_pixel(nx as u32, ny as u32);
                    (0..3).for_each(|c| sum[c] += p[c] as u32);
                    sum[3] += 1;
                }
            }
            if sum[3] > 0 {
                let [r, g, b, n] = sum;
                full.put_pixel(x as u32, y as u32, image::Rgba([(r / n) as u8, (g / n) as u8, (b / n) as u8, 0]));
                *known = true;
            }
        }
    }
}

/// Writes seconds `from` to `to` of a video, enlarged, to the MP4 `out`, with its sound.
pub fn video(
    file: &Path,
    (from, to): (f32, f32),
    way: Way,
    out: &Path,
    tell: &mut dyn FnMut(f32) -> bool,
) -> Result<(), String> {
    let info = media::probe(file)?;
    if info.width == 0 || info.height == 0 {
        return Err("no usable picture in this video".into());
    }
    if !fits(info.width, info.height, way.by, true) {
        return Err("the video is too large to enlarge".into());
    }
    let look = media::look(file);
    if !worth(seconds(speed()?, info.width, info.height, (to - from) * look.fps)) {
        return Err("this clip would take hours to enlarge on this computer: cut it shorter first".into());
    }
    // H.264 needs even sides.
    let (w, h) = ((info.width as usize / 2 * 2).max(16), (info.height as usize / 2 * 2).max(16));
    let clip = Clip { file, from, length: to - from, w, h };
    let by = way.by as usize;
    let (wide, size) = (w * by, w * by * h * by);
    write_frames(&clip, out, (wide, h * by), tell, &mut |_, frame, go_on| {
        let plane = w * h;
        let px = |x: usize, y: usize| {
            let at = y * w + x;
            let (y, u, v) = (frame[at] as f32 - 16.0, frame[plane + at] as f32, frame[2 * plane + at] as f32);
            let (y, u, v) = (y / 219.0, (u - 128.0) / 224.0, (v - 128.0) / 224.0);
            [y + 1.402 * v, y - 0.344_136 * u - 0.714_136 * v, y + 1.772 * u]
        };
        let mut large = vec![0; size * 3];
        let put = &mut |x: usize, y: usize, row: &[Rgb]| {
            for (i, [r, g, b]) in row.iter().enumerate() {
                let light = 0.299 * r + 0.587 * g + 0.114 * b;
                let at = y * wide + x + i;
                large[at] = (16.0 + 219.0 * light).round() as u8;
                large[size + at] = (128.0 + 224.0 * (b - light) / 1.772).round() as u8;
                large[2 * size + at] = (128.0 + 224.0 * (r - light) / 1.402).round() as u8;
            }
        };
        enlarge((w, h), way, &px, put, go_on)?;
        *frame = large;
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smooth_enlargement_keeps_even_colours_and_slopes() {
        let even = smooth(&[[0.3, 0.7]; 12], 4, 4);
        assert!(even.iter().all(|v| (v[0] - 0.3).abs() < 1e-5 && (v[1] - 0.7).abs() < 1e-5));
        let slope: Vec<[f32; 1]> = (0..64).map(|i| [(i % 8) as f32]).collect();
        let large = smooth(&slope, 8, 2);
        // Away from the edges each place has the value that the slope has there.
        (6..10).for_each(|x| assert!((large[8 * 16 + x][0] - ((x as f32 + 0.5) / 2.0 - 0.5)).abs() < 1e-4));
    }
}
