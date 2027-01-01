//! Pages of a PDF as pictures, to draw and write over.
use hayro::hayro_interpret::InterpreterSettings;
use hayro::hayro_syntax::Pdf;
use hayro::vello_cpu::color::palette::css::WHITE;
use hayro::{render, PixmapSettings, RenderCache, RenderSettings};
use image::codecs::jpeg::JpegEncoder;
use image::{ExtendedColorType, ImageEncoder};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use studio_core::pages::canvas_for;

pub const KIND: &str = "pdf";
/// A larger file is refused, as it is held in memory.
const MOST_BYTES: u64 = 300_000_000;
/// Pixels of one page's picture.
const MOST_PIXELS: f32 = 24e6;
/// Above this, a page that is mostly a photo is kept as a JPEG.
const LARGE: usize = 3_000_000;

/// A page that was made into a picture.
#[derive(Clone, Debug, PartialEq)]
pub struct Sheet {
    pub path: PathBuf,
    /// The canvas that stands for the page.
    pub size: (u32, u32),
    /// Canvas pixels for each pixel of the picture.
    pub scale: f32,
}

pub struct Sheets(Pdf);

const DAMAGED: &str = "the PDF file is damaged";

/// Does something with a file that may be damaged in ways nobody thought of.
fn guarded<T>(f: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    catch_unwind(AssertUnwindSafe(f)).unwrap_or_else(|_| Err(DAMAGED.into()))
}

impl Sheets {
    pub fn open(path: &Path) -> Result<Self, String> {
        if std::fs::metadata(path).map_err(|e| e.to_string())?.len() > MOST_BYTES {
            return Err("the PDF file is too large".into());
        }
        let data = std::fs::read(path).map_err(|e| e.to_string())?;
        let pdf = guarded(|| {
            // The kinds of errors have no public name, only their text.
            Pdf::new(data).map_err(|e| match e.to_string() {
                e if e.contains("decrypt") => "the PDF file is locked with a password".to_string(),
                _ => DAMAGED.into(),
            })
        })?;
        let sheets = Self(pdf);
        if sheets.count() == 0 {
            return Err(DAMAGED.into());
        }
        Ok(sheets)
    }

    pub fn count(&self) -> usize {
        self.0.pages().len()
    }

    /// Draws these pages, counted from 0, into `folder`. `name` gives the files their name.
    /// If it is stopped or fails, no file stays.
    pub fn draw(
        &self,
        pages: std::ops::Range<usize>,
        folder: &Path,
        name: &str,
        tell: &mut dyn FnMut(f32) -> bool,
    ) -> Result<Vec<Sheet>, String> {
        std::fs::create_dir_all(folder).map_err(|e| e.to_string())?;
        let mut made = Vec::new();
        let count = pages.len().max(1);
        for (done, page) in pages.enumerate() {
            let sheet = if tell(done as f32 / count as f32) {
                guarded(|| self.sheet(page, folder, name))
            } else {
                Err("cancelled".into())
            };
            match sheet {
                Ok(sheet) => made.push(sheet),
                Err(e) => {
                    made.iter().for_each(|s: &Sheet| crate::media::discard(&s.path));
                    return Err(e);
                }
            }
        }
        Ok(made)
    }

    fn sheet(&self, i: usize, folder: &Path, name: &str) -> Result<Sheet, String> {
        let page = self.0.pages().get(i).ok_or("the PDF has no such page")?;
        let (w, h) = page.render_dimensions();
        if !(w >= 1.0 && h >= 1.0 && w.is_finite() && h.is_finite()) {
            return Err(DAMAGED.into());
        }
        let size = canvas_for((w, h));
        // Twice as fine as the canvas, which is enough for paper.
        let fine = (MOST_PIXELS / (size.0 as f32 * size.1 as f32)).sqrt().min(2.0);
        let settings =
            PixmapSettings { x_scale: size.0 as f32 * fine / w, y_scale: size.1 as f32 * fine / h, bg_color: WHITE };
        let (cache, how) = (RenderCache::new(), InterpreterSettings::default());
        let picture = render(page, &cache, &how, &RenderSettings::default(), &settings);
        let (width, height) = (picture.width() as u32, picture.height() as u32);
        let rgb: Vec<u8> =
            picture.data_as_u8_slice().as_chunks::<4>().0.iter().flat_map(|p| [p[0], p[1], p[2]]).collect();
        drop(picture);

        let text = |e: image::ImageError| e.to_string();
        let mut data = Vec::new();
        let png = image::codecs::png::PngEncoder::new(&mut data);
        png.write_image(&rgb, width, height, ExtendedColorType::Rgb8).map_err(text)?;
        let mut kind = "png";
        if data.len() > LARGE {
            let mut jpeg = Vec::new();
            let encoder = JpegEncoder::new_with_quality(&mut jpeg, 92);
            encoder.write_image(&rgb, width, height, ExtendedColorType::Rgb8).map_err(text)?;
            if jpeg.len() * 2 < data.len() {
                (data, kind) = (jpeg, "jpg");
            }
        }
        let file = |n: u32| {
            let more = if n == 1 { String::new() } else { format!(" ({n})") };
            folder.join(format!("{name} {}{more}.{kind}", i + 1))
        };
        let path = (1..).map(file).find(|p| !p.exists()).ok_or("no free name")?;
        std::fs::write(&path, data).map_err(|e| e.to_string())?;
        Ok(Sheet { path, size, scale: size.0 as f32 / width as f32 })
    }
}
