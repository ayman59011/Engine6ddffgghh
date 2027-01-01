//! Pages of a project as one PDF, or as a picture each. Every page is a picture, so it looks exactly
//! as it does in the window, whatever fonts and effects it uses.
use crate::{media, Renderer};
use image::codecs::jpeg::JpegEncoder;
use image::codecs::png::{CompressionType, FilterType, PngEncoder};
use image::{ExtendedColorType, ImageEncoder};
use pdf_writer::{Content, Filter, Finish, Name, Pdf, Rect, Ref, TextStr};
use std::path::{Path, PathBuf};
use studio_core::{pages::pixels_per_inch, Project};

/// For paper held in the hand.
const PRINT: f32 = 300.0;
/// Larger pictures take too much memory.
const MOST_PIXELS: f32 = 50e6;

/// Output pixels for each canvas pixel, to look sharp on a screen or on paper.
pub fn sharpness(p: &Project, print: bool) -> f32 {
    let pixels = p.width as f32 * p.height as f32;
    let scale = if print { (PRINT / pixels_per_inch(p.width, p.height)).clamp(1.0, 4.0) } else { 1.0 };
    scale.min((MOST_PIXELS / pixels).sqrt())
}

/// Writes these pages, by their ids, to one file with a page for each.
pub(crate) fn pdf(
    p: &Project,
    base: &Path,
    ids: &[u64],
    print: bool,
    out: &Path,
    progress: &mut dyn FnMut(f32) -> bool,
) -> Result<(), String> {
    if ids.is_empty() {
        return Err("choose at least one page".into());
    }
    let mut file = Pdf::new();
    let (catalog, tree, info) = (Ref::new(1), Ref::new(2), Ref::new(3));
    // Each page has three parts: itself, what is drawn on it, and its picture.
    let part = |i: usize, n: i32| Ref::new(4 + i as i32 * 3 + n);
    file.catalog(catalog).pages(tree);
    file.pages(tree).kids((0..ids.len()).map(|i| part(i, 0))).count(ids.len() as i32);
    file.document_info(info).title(TextStr(&p.name)).producer(TextStr("Motion Studio"));
    let mut renderer = Renderer::new(base);
    for (i, id) in ids.iter().enumerate() {
        if !progress(i as f32 / ids.len() as f32) {
            return Err("cancelled".into());
        }
        let page = p.with_page(*id).ok_or_else(|| format!("no page with id {id}"))?;
        let frame = renderer.frame(&page, page.best_moment(), sharpness(&page, print))?;
        let (w, h) = (frame.width(), frame.height());
        // Paper is white where nothing is drawn. The colours are multiplied by their opacity already.
        let rgb: Vec<u8> = frame
            .data()
            .as_chunks::<4>()
            .0
            .iter()
            .flat_map(|[r, g, b, a]| [r, g, b].map(|c| c.saturating_add(255 - a)))
            .collect();
        drop(frame);
        let (data, exact) = squeeze(&rgb, w, h)?;
        drop(rgb);

        let inch = pixels_per_inch(page.width, page.height);
        let size = (page.width as f32 / inch * 72.0, page.height as f32 / inch * 72.0);
        let mut it = file.page(part(i, 0));
        it.media_box(Rect::new(0.0, 0.0, size.0, size.1)).parent(tree).contents(part(i, 1));
        it.resources().x_objects().pair(Name(b"P"), part(i, 2));
        it.finish();
        let mut content = Content::new();
        content.transform([size.0, 0.0, 0.0, size.1, 0.0, 0.0]).x_object(Name(b"P"));
        file.stream(part(i, 1), &content.finish());
        let mut picture = file.image_xobject(part(i, 2), &data);
        picture.width(w as i32).height(h as i32).bits_per_component(8);
        picture.color_space().device_rgb();
        if exact {
            picture.filter(Filter::FlateDecode);
            picture.decode_parms().predictor(pdf_writer::types::Predictor::PngOptimum).colors(3).columns(w as i32);
        } else {
            picture.filter(Filter::DctDecode);
        }
    }
    std::fs::write(out, file.finish()).map_err(|e| e.to_string())?;
    progress(1.0);
    Ok(())
}

/// The picture without any loss, and true; or as a JPEG where that is much smaller, as for photos.
fn squeeze(rgb: &[u8], w: u32, h: u32) -> Result<(Vec<u8>, bool), String> {
    let mut png = Vec::new();
    PngEncoder::new_with_quality(&mut png, CompressionType::Default, FilterType::Adaptive)
        .write_image(rgb, w, h, ExtendedColorType::Rgb8)
        .map_err(|e| e.to_string())?;
    let exact = png_data(&png);
    if exact.len() > 500_000 {
        let mut jpeg = Vec::new();
        let encoder = JpegEncoder::new_with_quality(&mut jpeg, 94);
        encoder.write_image(rgb, w, h, ExtendedColorType::Rgb8).map_err(|e| e.to_string())?;
        if jpeg.len() * 3 < exact.len() {
            return Ok((jpeg, false));
        }
    }
    Ok((exact, true))
}

/// The compressed pixels of a PNG file, which a PDF can hold as they are.
fn png_data(mut png: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    png = png.get(8..).unwrap_or_default();
    while let Some((length, rest)) = png.split_first_chunk::<4>() {
        let length = u32::from_be_bytes(*length) as usize;
        if rest.starts_with(b"IDAT") {
            out.extend_from_slice(rest.get(4..4 + length).unwrap_or_default());
        }
        png = rest.get(8 + length..).unwrap_or_default();
    }
    out
}

/// Saves these pages, by their ids, as a PNG picture each. Those that were finished before an error stay.
pub fn export_pictures(
    p: &Project,
    base: &Path,
    files: &[(PathBuf, u64)],
    print: bool,
    progress: &mut dyn FnMut(f32) -> bool,
) -> Result<(), String> {
    let mut renderer = Renderer::new(base);
    for (i, (out, id)) in files.iter().enumerate() {
        if !progress(i as f32 / files.len() as f32) {
            return Err("cancelled".into());
        }
        let page = p.with_page(*id).ok_or_else(|| format!("no page with id {id}"))?;
        let frame = renderer.frame(&page, page.best_moment(), sharpness(&page, print))?;
        let part = out.with_extension("part.png");
        let saved = frame.save_png(&part).map_err(|e| e.to_string());
        if let Err(e) = saved.and_then(|_| std::fs::rename(&part, out).map_err(|e| e.to_string())) {
            media::discard(&part);
            return Err(e);
        }
    }
    progress(1.0);
    Ok(())
}

/// Saves these pages as one PDF. The file appears only when complete.
pub fn export_pdf(
    p: &Project,
    base: &Path,
    ids: &[u64],
    print: bool,
    out: &Path,
    progress: &mut dyn FnMut(f32) -> bool,
) -> Result<(), String> {
    let part = out.with_extension("part.pdf");
    let made = pdf(p, base, ids, print, &part, progress);
    let result = made.and_then(|_| std::fs::rename(&part, out).map_err(|e| e.to_string()));
    if result.is_err() {
        media::discard(&part);
    }
    result
}
