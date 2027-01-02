//! Pages of a project as one PDF, or as a picture each. Every page is a picture, so it looks exactly
//! as it does in the window, whatever fonts and effects it uses. Its words lie over it unseen, to be
//! found, marked and copied.
use crate::words::{right_to_left, Placed};
use crate::{media, Renderer};
use image::codecs::jpeg::JpegEncoder;
use image::codecs::png::{CompressionType, FilterType, PngEncoder};
use image::{ExtendedColorType, ImageEncoder};
use pdf_writer::types::{SystemInfo, TextRenderingMode, UnicodeCmap};
use pdf_writer::{Content, Filter, Finish, Name, Pdf, Rect, Ref, Str, TextStr};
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
    let mut next = part(ids.len(), 0);
    let nothing = next.bump();
    let mut drawn = Content::new();
    drawn.start_color_glyph(WIDE);
    file.stream(nothing, &drawn.finish());
    let mut renderer = Renderer::new(base);
    for (i, id) in ids.iter().enumerate() {
        if !progress(i as f32 / ids.len() as f32) {
            return Err("cancelled".into());
        }
        let page = p.with_page(*id).ok_or_else(|| format!("no page with id {id}"))?;
        let frame = renderer.frame(&page, page.best_moment(), sharpness(&page, print))?;
        let words = renderer.readable(&page, page.best_moment())?;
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
        let letters = letters(&words);
        let fonts: Vec<(String, Ref)> =
            (0..letters.len().div_ceil(EACH)).map(|n| (format!("F{n}"), next.bump())).collect();
        let mut with = it.resources();
        with.x_objects().pair(Name(b"P"), part(i, 2));
        if !fonts.is_empty() {
            with.fonts().pairs(fonts.iter().map(|(name, font)| (Name(name.as_bytes()), *font)));
        }
        with.finish();
        it.finish();
        for (font, letters) in fonts.iter().zip(letters.chunks(EACH)) {
            unseen_font(&mut file, font.1, next.bump(), nothing, letters);
        }
        let mut content = Content::new();
        content.save_state();
        content.transform([size.0, 0.0, 0.0, size.1, 0.0, 0.0]).x_object(Name(b"P"));
        content.restore_state();
        write_words(&mut content, &words, &letters, 72.0 / inch, size.1);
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

/// How many letters one unseen font has at most, and how wide each is, in thousandths of its size.
const EACH: usize = 255;
const WIDE: f32 = 500.0;

/// Every letter of the words once, and the space between them.
fn letters(words: &[Placed]) -> Vec<char> {
    let mut all: Vec<char> = words.iter().flat_map(|w| w.text.chars()).collect();
    if !all.is_empty() {
        all.push(' ');
    }
    all.sort_unstable();
    all.dedup();
    all
}

/// A font whose letters draw nothing and only say which ones they are.
fn unseen_font(file: &mut Pdf, id: Ref, names: Ref, nothing: Ref, letters: &[char]) {
    let count = letters.len() as u8;
    let mut font = file.type3_font(id);
    font.bbox(Rect::new(0.0, -250.0, WIDE, 900.0)).matrix([0.001, 0.0, 0.0, 0.001, 0.0, 0.0]);
    font.char_procs().pair(Name(b"n"), nothing);
    font.encoding_custom().differences().consecutive(1, letters.iter().map(|_| Name(b"n")));
    font.first_char(1).last_char(count).widths(letters.iter().map(|_| WIDE)).to_unicode(names);
    font.finish();
    let about = SystemInfo { registry: Str(b"Adobe"), ordering: Str(b"UCS"), supplement: 0 };
    let mut map = UnicodeCmap::<u8>::new(Name(b"Words"), about);
    for (code, letter) in (1..=count).zip(letters) {
        map.pair(code, *letter);
    }
    file.cmap(names, &map.finish());
}

/// Lays the words over the picture. `k` is points for each canvas pixel and `tall` the page's height in points.
fn write_words(content: &mut Content, words: &[Placed], letters: &[char], k: f32, tall: f32) {
    if words.is_empty() {
        return;
    }
    content.begin_text().set_text_rendering_mode(TextRenderingMode::Invisible);
    for w in words {
        let length = |v: [f32; 2]| v[0].hypot(v[1]).max(1e-3);
        let (wide, size) = (length(w.along), length(w.up));
        let count = w.text.chars().count().max(1) as f32;
        // Readers expect letters from left to right as they are seen, and turn Arabic round themselves.
        let turned = right_to_left(&w.text);
        let level = if turned { unicode_bidi::Level::rtl() } else { unicode_bidi::Level::ltr() };
        let bidi = unicode_bidi::ParagraphBidiInfo::new(&w.text, Some(level));
        let seen = bidi.reorder_line(0..w.text.len());
        let begin = if turned { [w.start[0] + w.along[0], w.start[1] + w.along[1]] } else { w.start };
        let side = if turned { -wide } else { wide };
        let (x, y) = (w.along.map(|v| v / side), w.up.map(|v| v / size));
        let letter = wide / count;
        content.set_text_matrix([x[0], -x[1], y[0], -y[1], begin[0] * k, tall - begin[1] * k]);
        content.set_horizontal_scaling(letter / (WIDE / 1000.0 * size) * 100.0);
        let space = if w.last { "" } else { " " };
        let (before, after) = if turned { (space, "") } else { ("", space) };
        if turned && !w.last {
            // The space is on the left of the word.
            let begin = [begin[0] - x[0] * letter, begin[1] - x[1] * letter];
            content.set_text_matrix([x[0], -x[1], y[0], -y[1], begin[0] * k, tall - begin[1] * k]);
        }
        let all = before.chars().chain(seen.chars()).chain(after.chars());
        let codes: Vec<usize> = all.filter_map(|c| letters.binary_search(&c).ok()).collect();
        for same in codes.chunk_by(|a, b| a / EACH == b / EACH) {
            content.set_font(Name(format!("F{}", same[0] / EACH).as_bytes()), size * k);
            let bytes: Vec<u8> = same.iter().map(|c| (c % EACH) as u8 + 1).collect();
            content.show(Str(&bytes));
        }
    }
    content.end_text();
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
