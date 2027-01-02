//! Finds the people in a picture or a video, or only their skin. The result is a small grey file of its own, white where
//! a person is, so the original keeps its quality and the choice can be undone.
//!
//! The model is Google's MediaPipe Selfie Multiclass (Apache 2.0), converted to ONNX. It runs on this
//! computer.
use crate::media;
use image::imageops::{resize, FilterType};
use image::{GrayImage, ImageBuffer, Luma, RgbImage};
use rayon::prelude::*;
use rten::Model;
use rten_tensor::prelude::*;
use rten_tensor::NdTensor;
use std::io::{Read, Write};
use std::path::Path;
use std::process::{Child, Stdio};
use std::sync::OnceLock;

static MODEL: &[u8] = include_bytes!("../../../assets/person.onnx");
/// Side of the square picture that the model looks at.
const SEEN: u32 = 256;
/// Longest side of the result.
const SIDE: u32 = 960;
/// Frames a second in the result of a video.
pub const FPS: u32 = 30;

type Grey = ImageBuffer<Luma<f32>, Vec<f32>>;

fn model() -> Result<&'static Model, String> {
    static LOADED: OnceLock<Result<Model, String>> = OnceLock::new();
    LOADED.get_or_init(|| Model::load_static_slice(MODEL).map_err(|e| e.to_string())).as_ref().map_err(|e| e.clone())
}

fn result_size(w: u32, h: u32) -> (u32, u32) {
    let k = (SIDE as f32 / w.max(h) as f32).min(1.0);
    // H.264 needs even sides.
    let even = |v: u32| ((v as f32 * k / 2.0).round() as u32 * 2).max(16);
    (even(w), even(h))
}

/// What is looked for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Find {
    People,
    /// The skin of faces and bodies, without eyes, lips and brows.
    Skin,
}

/// How much each pixel belongs to a person or to skin, 0 to 1.
fn find(picture: &RgbImage, what: Find) -> Result<Grey, String> {
    let small = resize(picture, SEEN, SEEN, FilterType::Triangle);
    let side = SEEN as usize;
    let input =
        NdTensor::from_fn([1, side, side, 3], |[_, y, x, c]| small.as_raw()[(y * side + x) * 3 + c] as f32 / 255.0);
    let out = model()?.run_one(input.view().into(), None).map_err(|e| e.to_string())?;
    let out: NdTensor<f32, 4> = out.try_into().map_err(|_| "the model gave an unknown answer")?;
    let kinds = out.size(3);
    // Background, hair, skin of the body, skin of the face, clothes, and things worn.
    let coarse = Grey::from_fn(SEEN, SEEN, |x, y| {
        let all = (0..kinds).map(|k| out[[0, y as usize, x as usize, k]]);
        let most = all.clone().fold(f32::MIN, f32::max);
        let sum: f32 = all.map(|v| (v - most).exp()).sum();
        let share = |k: usize| (out[[0, y as usize, x as usize, k]] - most).exp() / sum;
        Luma([match what {
            Find::People => 1.0 - share(0),
            Find::Skin => share(2) + share(3),
        }])
    });
    let (w, h) = picture.dimensions();
    let found = follow_edges(picture, &resize(&coarse, w, h, FilterType::Triangle));
    Ok(if what == Find::Skin { only_skin_colour(picture, found) } else { found })
}

/// Takes eyes, lips, brows and teeth out of a mask of whole faces: what differs from the skin around it.
fn only_skin_colour(picture: &RgbImage, mut mask: Grey) -> Grey {
    let (w, h) = (mask.width() as usize, mask.height() as usize);
    let share = mask.as_raw().iter().sum::<f32>();
    if share < 16.0 {
        return mask;
    }
    let r = ((share.sqrt() / 7.0) as usize).clamp(3, w.max(h) / 8);
    let parts: [Vec<f32>; 3] = {
        let of = |k: [f32; 3]| {
            picture.pixels().map(|p| (0..3).map(|c| p[c] as f32 * k[c]).sum::<f32>() / 255.0).collect::<Vec<f32>>()
        };
        [of([0.3, 0.59, 0.11]), of([0.5, -0.42, -0.08]), of([-0.17, -0.33, 0.5])]
    };
    // Twice: the second time the things that were found no longer pull the mean.
    let whole = mask.clone();
    for _ in 0..2 {
        let under = average(mask.as_raw(), w, h, r);
        let usual = parts.each_ref().map(|v| {
            let v: Vec<f32> = v.iter().zip(mask.as_raw()).map(|(v, m)| v * m).collect();
            average(&v, w, h, r)
        });
        for (i, m) in mask.iter_mut().enumerate() {
            let off = |c: usize| parts[c][i] - usual[c][i] / under[i].max(1e-4);
            // Shade is usual on a face, and a lighter spot is mostly shine: colour tells more.
            let light = off(0) / if off(0) < 0.0 { 0.2 } else { 0.3 };
            // Lips have more blue in them than skin of any tone, while sore or sunburnt skin has not.
            // So has shine, but that is lighter too.
            let blue = off(2) / if off(2) > 0.0 { 0.013 + off(0).max(0.0) * 0.25 } else { 0.06 };
            let far = (light * light + (off(1) / 0.06).powi(2) + blue * blue).sqrt();
            let v = (2.0 - far).clamp(0.0, 1.0);
            *m = whole.as_raw()[i] * v * v * (3.0 - 2.0 * v);
        }
    }
    let soft = average(mask.as_raw(), w, h, (r / 24).max(1));
    Grey::from_raw(w as u32, h as u32, soft).unwrap_or(mask)
}

/// Moves the soft edge of `mask` onto the edges in the picture (a guided filter).
fn follow_edges(picture: &RgbImage, mask: &Grey) -> Grey {
    let (w, h) = (mask.width() as usize, mask.height() as usize);
    let light: Vec<f32> =
        picture.pixels().map(|p| (p[0] as f32 * 0.3 + p[1] as f32 * 0.59 + p[2] as f32 * 0.11) / 255.0).collect();
    let m = mask.as_raw();
    let r = (w.max(h) / 120).max(2);
    let mean = |v: Vec<f32>| average(&v, w, h, r);
    let product = |a: &[f32], b: &[f32]| a.iter().zip(b).map(|(a, b)| a * b).collect::<Vec<f32>>();
    let (light_mean, mask_mean) = (mean(light.clone()), mean(m.clone()));
    let (both, square) = (mean(product(&light, m)), mean(product(&light, &light)));
    let mut a = vec![0.0; w * h];
    let mut b = vec![0.0; w * h];
    for i in 0..w * h {
        let spread = square[i] - light_mean[i] * light_mean[i];
        a[i] = (both[i] - light_mean[i] * mask_mean[i]) / (spread + 1e-3);
        b[i] = mask_mean[i] - a[i] * light_mean[i];
    }
    let (a, b) = (mean(a), mean(b));
    // Nearly nothing becomes nothing, so that no haze of the background is left.
    let clear = |v: f32| {
        let v = ((v - 0.15) / 0.7).clamp(0.0, 1.0);
        v * v * (3.0 - 2.0 * v)
    };
    let data = (0..w * h).map(|i| clear(a[i] * light[i] + b[i])).collect();
    Grey::from_raw(w as u32, h as u32, data).unwrap_or_else(|| mask.clone())
}

/// The mean of the square of `r` pixels around each pixel.
pub(crate) fn average(v: &[f32], w: usize, h: usize, r: usize) -> Vec<f32> {
    /// Means along rows, written as columns.
    fn rows(v: &[f32], w: usize, h: usize, r: usize) -> Vec<f32> {
        let mut out = vec![0.0; v.len()];
        out.par_chunks_mut(w).zip(v.par_chunks(w)).for_each(|(out, row)| {
            let mut sum: f32 = row[..r.min(w)].iter().sum();
            let mut count = r.min(w);
            for x in 0..w {
                if x + r < w {
                    sum += row[x + r];
                    count += 1;
                }
                if x > r {
                    sum -= row[x - r - 1];
                    count -= 1;
                }
                out[x] = sum / count as f32;
            }
        });
        let mut turned = vec![0.0; v.len()];
        turned.par_chunks_mut(h).enumerate().for_each(|(x, column)| {
            column.iter_mut().enumerate().for_each(|(y, c)| *c = out[y * w + x]);
        });
        turned
    }
    rows(&rows(v, w, h, r), h, w, r)
}

fn bytes(mask: &Grey) -> Vec<u8> {
    mask.as_raw().iter().map(|v| (v * 255.0).round() as u8).collect()
}

const NO_SKIN: &str = "no skin was found here";

/// Whether the mask shows more than a speck.
fn any(mask: &Grey) -> bool {
    let shown = mask.iter().filter(|v| **v > 0.5).count();
    shown * 5000 > mask.len()
}

/// Writes the people or skin of a picture to the PNG `out`.
pub fn picture(file: &Path, what: Find, out: &Path) -> Result<(), String> {
    let text = |e: image::ImageError| e.to_string();
    let full = crate::media::open(file)?;
    let (w, h) = result_size(full.width(), full.height());
    let mask = find(&resize(&full.to_rgb8(), w, h, FilterType::Triangle), what)?;
    if what == Find::Skin && !any(&mask) {
        return Err(NO_SKIN.into());
    }
    std::fs::create_dir_all(out.parent().ok_or("no folder")?).map_err(|e| e.to_string())?;
    GrayImage::from_raw(w, h, bytes(&mask)).ok_or("bad picture size")?.save(out).map_err(text)
}

/// Writes the people or skin in seconds `from` to `to` of a video to the MP4 `out`, 30 frames a second.
/// `tell` gets the part done, 0 to 1, and stops the work by returning false.
pub fn video(
    file: &Path,
    what: Find,
    (from, to): (f32, f32),
    out: &Path,
    tell: &mut dyn FnMut(f32) -> bool,
) -> Result<(), String> {
    let info = media::probe(file)?;
    if info.width == 0 {
        return Err("no usable picture in this video".into());
    }
    std::fs::create_dir_all(out.parent().ok_or("no folder")?).map_err(|e| e.to_string())?;
    let part = out.with_extension("part.mp4");
    let (w, h) = result_size(info.width, info.height);
    let need = |e: std::io::Error| format!("video needs ffmpeg installed ({e})");
    let mut reader = media::tool("ffmpeg")
        .args(["-v", "quiet", "-nostdin", "-protocol_whitelist", "file,pipe"])
        .args(["-ss", &from.to_string(), "-t", &(to - from).to_string(), "-i"])
        .arg(media::input(file))
        .args(["-an", "-vf", &format!("fps={FPS},scale={w}:{h}"), "-f", "rawvideo", "-pix_fmt", "rgb24", "pipe:1"])
        .stdout(Stdio::piped())
        .spawn()
        .map_err(need)?;
    let writer = media::tool("ffmpeg")
        .args(["-v", "quiet", "-y", "-f", "rawvideo", "-pix_fmt", "gray", "-s", &format!("{w}x{h}")])
        .args(["-r", &FPS.to_string(), "-i", "pipe:0", "-c:v", "libx264", "-preset", "veryfast", "-crf", "16"])
        .args(["-pix_fmt", "yuv420p"])
        .arg(media::input(&part))
        .stdin(Stdio::piped())
        .spawn()
        .map_err(need);
    let mut writer = match writer {
        Ok(w) => w,
        Err(e) => {
            stop(&mut reader);
            return Err(e);
        }
    };
    let result = pass(&mut reader, &mut writer, what, (w, h), ((to - from) * FPS as f32).max(1.0), tell);
    stop(&mut reader);
    let result = match result {
        Ok(()) => match writer.wait() {
            Ok(s) if s.success() => std::fs::rename(&part, out).map_err(|e| e.to_string()),
            _ => Err("ffmpeg could not write the cut-out".into()),
        },
        Err(e) => {
            // Its input has ended, so it stops by itself.
            let _ = writer.wait();
            Err(e)
        }
    };
    media::discard(&part);
    result
}

fn stop(c: &mut Child) {
    let _ = c.kill();
    let _ = c.wait();
}

/// Takes frames from `reader`, and gives the people or skin in them to `writer`.
fn pass(
    reader: &mut Child,
    writer: &mut Child,
    what: Find,
    (w, h): (u32, u32),
    total: f32,
    tell: &mut dyn FnMut(f32) -> bool,
) -> Result<(), String> {
    let mut frames = reader.stdout.take().ok_or("no video output")?;
    let mut out = writer.stdin.take().ok_or("no input")?;
    let mut before: Option<Grey> = None;
    let mut done = 0;
    let mut some = false;
    loop {
        let mut data = vec![0; (w * h * 3) as usize];
        if frames.read_exact(&mut data).is_err() {
            break;
        }
        let mut mask = find(&RgbImage::from_raw(w, h, data).ok_or("bad picture size")?, what)?;
        if let Some(before) = &before {
            // A part of the last frame stays where little changed, so that edges do not flicker.
            for (new, old) in mask.iter_mut().zip(before.iter()) {
                let keep = 0.45 * (1.0 - (*new - old).abs() * 2.0).max(0.0);
                *new += (old - *new) * keep;
            }
        }
        out.write_all(&bytes(&mask)).map_err(|e| e.to_string())?;
        some |= any(&mask);
        before = Some(mask);
        done += 1;
        if !tell((done as f32 / total).min(1.0)) {
            return Err("cancelled".into());
        }
    }
    if done == 0 {
        return Err("the video has no frame here".into());
    }
    if what == Find::Skin && !some {
        return Err(NO_SKIN.into());
    }
    Ok(())
}
