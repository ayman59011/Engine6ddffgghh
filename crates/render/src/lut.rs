//! Colour tables from `.cube` files, which turn each colour into another.
use rayon::prelude::*;
use std::path::Path;
use tiny_skia::Pixmap;

pub const KIND: &str = "cube";
/// Steps in each direction of the largest table.
const MOST: usize = 129;

pub struct Lut {
    /// Steps in each direction.
    pub(crate) size: usize,
    pub(crate) low: [f32; 3],
    pub(crate) high: [f32; 3],
    /// Red changes fastest, then green, then blue.
    pub(crate) table: Vec<[f32; 3]>,
}

impl Lut {
    pub fn open(path: &Path) -> Result<Self, String> {
        let about = std::fs::metadata(path).map_err(|_| format!("file not found: {}", path.display()))?;
        if about.len() > 200_000_000 {
            return Err("the LUT file is damaged: it is too large".into());
        }
        let data = std::fs::read(path).map_err(|e| format!("file not found: {} ({e})", path.display()))?;
        Self::read(&String::from_utf8_lossy(&data))
    }

    fn read(text: &str) -> Result<Self, String> {
        let damaged = |why: &str| format!("the LUT file is damaged: {why}");
        let three = |words: &[&str]| -> Option<[f32; 3]> {
            let [a, b, c] = words else { return None };
            let v = [a.parse().ok()?, b.parse().ok()?, c.parse().ok()?];
            v.iter().all(|n: &f32| n.is_finite()).then_some(v)
        };
        let (mut size, mut low, mut high, mut table) = (0, [0.0; 3], [1.0; 3], Vec::new());
        for line in text.trim_start_matches('\u{feff}').lines() {
            let words: Vec<&str> = line.split_whitespace().collect();
            let Some(first) = words.first().filter(|w| !w.starts_with('#')) else { continue };
            let bounds = || three(&words[1..]).ok_or_else(|| damaged("its range cannot be read"));
            match first.to_ascii_uppercase().as_str() {
                "TITLE" => {}
                "LUT_1D_SIZE" => return Err("this LUT is not supported: only 3D .cube files are".into()),
                "LUT_3D_SIZE" => {
                    size = words.get(1).and_then(|n| n.parse().ok()).unwrap_or(0);
                    if !(2..=MOST).contains(&size) {
                        return Err(format!("this LUT is not supported: its size must be 2 to {MOST}"));
                    }
                }
                "LUT_3D_INPUT_RANGE" => {
                    let ends: Vec<f32> = words[1..].iter().filter_map(|n| n.parse().ok()).collect();
                    let [a, b] = ends[..] else { return Err(damaged("its range cannot be read")) };
                    (low, high) = ([a; 3], [b; 3]);
                }
                "DOMAIN_MIN" => low = bounds()?,
                "DOMAIN_MAX" => high = bounds()?,
                // Words that other programs add mean nothing here.
                word if word.starts_with(|c: char| c.is_ascii_alphabetic()) && word != "NAN" && word != "INF" => {}
                _ => {
                    table.push(three(&words).ok_or_else(|| damaged("a line of colours cannot be read"))?);
                    if table.len() > MOST.pow(3) {
                        return Err(damaged("it has too many colours"));
                    }
                }
            }
        }
        if size == 0 {
            return Err(damaged("its size is missing"));
        }
        if table.len() != size.pow(3) {
            return Err(damaged(&format!("it has {} colours, not {}", table.len(), size.pow(3))));
        }
        if !(0..3).all(|i| high[i] - low[i] > 1e-6) {
            return Err(damaged("its range is empty"));
        }
        Ok(Self { size, low, high, table })
    }

    /// The colour between the eight nearest ones of the table.
    fn at(&self, c: [f32; 3]) -> [f32; 3] {
        let last = self.size - 1;
        let place: [(usize, f32); 3] = std::array::from_fn(|i| {
            let x = ((c[i] - self.low[i]) / (self.high[i] - self.low[i])).clamp(0.0, 1.0) * last as f32;
            let step = (x as usize).min(last - 1);
            (step, x - step as f32)
        });
        let mut out = [0.0; 3];
        for corner in 0..8 {
            let (mut index, mut weight, mut stride) = (0, 1.0, 1);
            for (i, (step, part)) in place.iter().enumerate() {
                let up = corner >> i & 1;
                index += (step + up) * stride;
                weight *= if up == 1 { *part } else { 1.0 - part };
                stride *= self.size;
            }
            let colour = self.table[index];
            (0..3).for_each(|i| out[i] += colour[i] * weight);
        }
        out
    }

    /// Changes the colour of each pixel, all the way when `amount` is 1.
    pub fn apply(&self, pix: &mut Pixmap, amount: f32) {
        let amount = amount.clamp(0.0, 1.0);
        pix.data_mut().par_chunks_exact_mut(4).for_each(|px| {
            let alpha = px[3] as f32;
            if alpha == 0.0 {
                return;
            }
            let c = [0, 1, 2].map(|i| px[i] as f32 / alpha);
            let new = self.at(c);
            for i in 0..3 {
                px[i] = ((c[i] + (new[i] - c[i]) * amount).clamp(0.0, 1.0) * alpha).round() as u8;
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tiny_skia::{Color, Pixmap};

    fn cube(size: usize, change: impl Fn([f32; 3]) -> [f32; 3]) -> String {
        let mut text = format!("# made here\nTITLE \"x\"\nLUT_3D_SIZE {size}\nDOMAIN_MIN 0 0 0\nDOMAIN_MAX 1 1 1\n\n");
        let step = |i: usize| i as f32 / (size - 1) as f32;
        for b in 0..size {
            for g in 0..size {
                for r in 0..size {
                    let [x, y, z] = change([step(r), step(g), step(b)]);
                    text += &format!("{x} {y} {z}\r\n");
                }
            }
        }
        text
    }

    #[test]
    fn colours_follow_the_table() {
        let mut pix = Pixmap::new(64, 1).unwrap();
        for (i, px) in pix.pixels_mut().iter_mut().enumerate() {
            let c = Color::from_rgba8((i * 4) as u8, 255 - (i * 3) as u8, (i * 2) as u8, 255 - (i % 3) as u8 * 90);
            *px = c.premultiply().to_color_u8();
        }
        let plain = pix.clone();
        Lut::read(&cube(17, |c| c)).unwrap().apply(&mut pix, 1.0);
        assert_eq!(pix.data(), plain.data(), "a neutral table changes nothing");
        let swap = Lut::read(&cube(2, |[r, g, b]| [b, g, r])).unwrap();
        swap.apply(&mut pix, 0.0);
        assert_eq!(pix.data(), plain.data());
        swap.apply(&mut pix, 1.0);
        for (a, b) in pix.pixels().iter().zip(plain.pixels()) {
            let near = |x: u8, y: u8| x.abs_diff(y) <= 1;
            assert!(near(a.red(), b.blue()) && near(a.green(), b.green()) && near(a.blue(), b.red()));
            assert_eq!(a.alpha(), b.alpha());
        }
    }

    #[test]
    fn damaged_and_unsupported_files_are_refused() {
        let whole = cube(4, |c| c);
        let cut = &whole[..whole.len() - 30];
        let nan = whole.replacen("\n0 0 0", "\nnan 0 0", 2);
        let cases = [
            ("", "damaged"),
            ("hello there", "damaged"),
            (cut, "damaged"),
            (&nan, "damaged"),
            ("LUT_3D_SIZE 2\n0 0", "damaged"),
            ("LUT_1D_SIZE 2\n0 0 0\n1 1 1", "not supported"),
            ("LUT_3D_SIZE 99999", "not supported"),
            ("LUT_3D_SIZE 2\nDOMAIN_MAX 0 0 0", "damaged"),
        ];
        for (text, why) in cases {
            let error = Lut::read(text).err().unwrap_or_else(|| panic!("accepted {text:?}"));
            assert!(error.contains(why), "{error}");
        }
        assert!(Lut::open(Path::new("none.cube")).is_err());
    }
}
