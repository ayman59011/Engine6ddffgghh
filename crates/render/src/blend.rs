//! Ways of mixing by hue, saturation, colour and light. The others are tiny-skia's own; these four of its are
//! too bright where a colour goes onto something dark, as it does not bring negative colours back.
use rayon::prelude::*;
use tiny_skia::{BlendMode, Pixmap, PixmapPaint};

pub fn by_light(mode: BlendMode) -> bool {
    matches!(mode, BlendMode::Hue | BlendMode::Saturation | BlendMode::Color | BlendMode::Luminosity)
}

/// Draws with `lay` on a sheet of its own, and mixes that into the canvas.
pub fn apart(canvas: &mut Pixmap, paint: &PixmapPaint, lay: impl FnOnce(&mut Pixmap, &PixmapPaint)) {
    let Some(mut sheet) = Pixmap::new(canvas.width(), canvas.height()) else { return };
    lay(&mut sheet, &PixmapPaint { blend_mode: BlendMode::SourceOver, opacity: 1.0, ..*paint });
    let row = canvas.width() as usize * 4;
    canvas.data_mut().par_chunks_mut(row).zip(sheet.data().par_chunks(row)).for_each(|(under, over)| {
        for (d, s) in under.as_chunks_mut::<4>().0.iter_mut().zip(over.as_chunks::<4>().0) {
            if s[3] > 0 {
                let part = |v: [u8; 4]| v.map(|v| v as f32 / 255.0);
                *d = mix(paint.blend_mode, part(*s).map(|v| v * paint.opacity), part(*d))
                    .map(|v| (v * 255.0 + 0.5) as u8);
            }
        }
    });
}

fn light(c: [f32; 3]) -> f32 {
    c[0] * 0.3 + c[1] * 0.59 + c[2] * 0.11
}

fn least(c: [f32; 3]) -> f32 {
    c[0].min(c[1]).min(c[2])
}

fn most(c: [f32; 3]) -> f32 {
    c[0].max(c[1]).max(c[2])
}

fn with_saturation(c: [f32; 3], s: f32) -> [f32; 3] {
    let (low, high) = (least(c), most(c));
    c.map(|v| if high > low { (v - low) * s / (high - low) } else { 0.0 })
}

/// The same colour with another light, kept between 0 and `full`.
fn with_light(c: [f32; 3], l: f32, full: f32) -> [f32; 3] {
    let more = l - light(c);
    let c = c.map(|v| v + more);
    let (low, high) = (least(c), most(c));
    c.map(|mut v| {
        if low < 0.0 {
            v = l + (v - l) * l / (l - low).max(1e-6);
        }
        if high > full {
            v = l + (v - l) * (full - l) / (high - l).max(1e-6);
        }
        v
    })
}

/// `s` over `d`, with colours already multiplied by how much they show.
fn mix(mode: BlendMode, s: [f32; 4], d: [f32; 4]) -> [f32; 4] {
    let (sa, da) = (s[3], d[3]);
    // Both are brought to the same share.
    let (own, under) = ([0, 1, 2].map(|c| s[c] * da), [0, 1, 2].map(|c| d[c] * sa));
    let spread = |c: [f32; 3]| most(c) - least(c);
    let both = match mode {
        BlendMode::Hue => with_light(with_saturation(own, spread(under)), light(under), sa * da),
        BlendMode::Saturation => with_light(with_saturation(under, spread(own)), light(under), sa * da),
        BlendMode::Color => with_light(own, light(under), sa * da),
        _ => with_light(under, light(own), sa * da),
    };
    let out = [0, 1, 2].map(|c| (s[c] * (1.0 - da) + d[c] * (1.0 - sa) + both[c]).clamp(0.0, 1.0));
    [out[0], out[1], out[2], sa + da - sa * da]
}
