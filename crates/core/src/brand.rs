//! The colours and fonts of a brand, put on a whole design at once.
use crate::*;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

pub const MOST_COLORS: usize = 6;

/// The user's own. Anything may be left empty.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct Brand {
    /// The most important first, at most 6.
    pub colors: Vec<String>,
    /// Font of the largest texts.
    pub title_font: String,
    /// Font of all other texts.
    pub text_font: String,
}

/// Greys, and colours so dark or pale that they read as black or white, are no one's brand.
fn is_plain([r, g, b, a]: [u8; 4]) -> bool {
    let (most, least) = (r.max(g).max(b) as i32, r.min(g).min(b) as i32);
    a == 0 || most - least < 28 || (most < 60 && most - least < 45)
}

/// As the eye sees it, 0 to 1.
fn light(c: [u8; 4]) -> f32 {
    let part = |v: u8| {
        let v = v as f32 / 255.0;
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * part(c[0]) + 0.7152 * part(c[1]) + 0.0722 * part(c[2])
}

/// How well one colour is read on another, 1 to 21.
pub fn contrast(a: [u8; 4], b: [u8; 4]) -> f32 {
    let (a, b) = (light(a), light(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// The colours of a layer, and how much of the canvas each covers.
fn colors_of(l: &mut Layer) -> Vec<(&mut String, f32)> {
    let scale = l.scale.at((l.start + l.end) / 2.0).abs();
    let mut all: Vec<(&mut String, f32)> = Vec::new();
    let mut area = 0.0;
    // What a gradient covers is not seen.
    let hidden = if l.gradient.is_some() { 0.0 } else { 1.0 };
    match &mut l.content {
        Content::Rect { width, height, color, .. }
        | Content::Ellipse { width, height, color }
        | Content::Shape { width, height, color, .. } => {
            area = *width * *height * scale * scale;
            all.push((color, area * hidden));
        }
        Content::Text { text, size, color, .. } => {
            area = *size * *size * text.chars().count() as f32 * 0.3 * scale * scale;
            all.push((color, area * hidden));
        }
        Content::Drawing { strokes, .. } => all.extend(strokes.iter_mut().map(|s| (&mut s.color, 1.0))),
        Content::Particles(p) => all.push((&mut p.color, 1.0)),
        Content::Wave(w) => all.push((&mut w.color, 1.0)),
        Content::Chart(c) => {
            area = c.width * c.height * scale * scale;
            all.extend([(&mut c.board, area), (&mut c.ink, 1.0)]);
        }
        Content::Table(c) => {
            area = c.width * c.size * 2.1 * scale * scale;
            let below = area * c.rows.len() as f32;
            all.extend([(&mut c.color, area), (&mut c.board, below), (&mut c.ink, 1.0)]);
        }
        // A QR code in other colours may not be read any more.
        Content::Control {}
        | Content::Qr(_)
        | Content::Image { .. }
        | Content::Video { .. }
        | Content::Audio { .. } => {}
    }
    all.extend(l.morphs.iter_mut().map(|m| (&mut m.color, m.width * m.height * scale * scale * hidden * 0.5)));
    if let Some(g) = &mut l.gradient {
        all.push((&mut g.from, area / 2.0));
        all.push((&mut g.to, area / 2.0));
    }
    all.push((&mut l.text_style.background, area * 2.0));
    all.push((&mut l.style.outline_color, 1.0));
    all
}

/// Whether the point is inside a shape that covers what is below it, and that shape's colour.
fn ground(l: &Layer, (x, y): (f32, f32), t: f32) -> Option<[u8; 4]> {
    let (w, h, color) = match &l.content {
        Content::Rect { width, height, color, .. }
        | Content::Ellipse { width, height, color }
        | Content::Shape { width, height, color, .. } => (*width, *height, color),
        _ => return None,
    };
    let k = l.scale.at(t).abs() / 2.0;
    let from_middle = (x - l.x.at(t), y - l.y.at(t));
    let inside = from_middle.0.abs() < w * k && from_middle.1.abs() < h * k;
    let color = match &l.gradient {
        None => parse_color(color)?,
        Some(g) => {
            // Its colour at this very place.
            let (sin, cos) = g.angle.to_radians().sin_cos();
            let long = ((w * cos).abs() + (h * sin).abs()).max(1.0) * k * 2.0;
            let part = ((from_middle.0 * cos + from_middle.1 * sin) / long + 0.5).clamp(0.0, 1.0);
            let (from, to) = (parse_color(&g.from)?, parse_color(&g.to)?);
            std::array::from_fn(|i| (from[i] as f32 * (1.0 - part) + to[i] as f32 * part) as u8)
        }
    };
    (inside && color[3] > 160 && l.visible && l.opacity.at(t) > 0.6).then_some(color)
}

/// Puts the brand on every page. Each colour of the design becomes one of the brand's, the one that covers most
/// the first; greys, black and white stay, and a text that could no longer be read turns black or white.
pub(crate) fn put(p: &mut Project, brand: &Brand) -> Result<(), String> {
    let mut own = Vec::new();
    for c in &brand.colors {
        own.push(parse_color(c).ok_or_else(|| format!("bad colour {c}"))?);
    }
    if own.len() > MOST_COLORS {
        return Err(format!("a brand has at most {MOST_COLORS} colours"));
    }
    let same = |a: [u8; 4], b: [u8; 4]| a[..3] == b[..3];
    let mut used: Vec<([u8; 4], f32)> = Vec::new();
    let mut count = |color: &str, area: f32| {
        let Some(c) = parse_color(color).filter(|c| !is_plain(*c)) else { return };
        match used.iter_mut().find(|u| same(u.0, c)) {
            Some(u) => u.1 += area,
            None => used.push((c, area)),
        }
    };
    let backs = [(&p.background, p.width, p.height)];
    for (color, w, h) in backs.into_iter().chain(p.pages.iter().map(|q| (&q.background, q.width, q.height))) {
        count(color, w as f32 * h as f32);
    }
    for l in p.layers.iter_mut().chain(p.pages.iter_mut().flat_map(|q| &mut q.layers)) {
        colors_of(l).into_iter().for_each(|(c, area)| count(c, area));
    }
    used.sort_by(|a, b| b.1.total_cmp(&a.1));
    // One that is the brand's already stays, so that putting it on twice changes nothing.
    let (kept, others): (Vec<_>, Vec<_>) = used.into_iter().partition(|u| own.iter().any(|o| same(*o, u.0)));
    let mut free: Vec<[u8; 4]> = own.iter().copied().filter(|o| !kept.iter().any(|k| same(k.0, *o))).collect();
    if free.is_empty() {
        free.clone_from(&own);
    }
    let map: Vec<([u8; 4], [u8; 4])> =
        others.iter().enumerate().filter_map(|(i, u)| Some((u.0, *free.get(i % free.len().max(1))?))).collect();
    let change = |color: &mut String| -> bool {
        let Some(c) = parse_color(color) else { return false };
        let Some((_, [r, g, b, _])) = map.iter().find(|m| same(m.0, c)) else { return false };
        *color =
            if c[3] == 255 { format!("#{r:02x}{g:02x}{b:02x}") } else { format!("#{r:02x}{g:02x}{b:02x}{:02x}", c[3]) };
        true
    };

    let open = (&mut p.background, &mut p.layers, p.duration);
    let rest = p.pages.iter_mut().map(|q| (&mut q.background, &mut q.layers, q.duration));
    for (background, layers, duration) in std::iter::once(open).chain(rest) {
        let mut changed = change(background);
        for l in layers.iter_mut() {
            for (c, _) in colors_of(l) {
                changed |= change(c);
            }
        }
        let size = |l: &Layer| match &l.content {
            Content::Text { size, .. } => size * l.scale.at((l.start + l.end) / 2.0).abs(),
            _ => 0.0,
        };
        let largest = layers.iter().map(size).fold(0.0, f32::max);
        for l in layers.iter_mut() {
            let wanted = if size(l) > 0.0 && size(l) >= largest * 0.7 { &brand.title_font } else { &brand.text_font };
            if let Some(font) = l.content.font_mut().filter(|_| !wanted.is_empty()) {
                font.clone_from(wanted);
            }
        }
        changed |= layers.iter().any(|l| matches!(l.content, Content::Chart(_)));
        if !changed {
            continue;
        }
        for i in 0..layers.len() {
            let l = &layers[i];
            let Some(color) = l.content.ink() else { continue };
            if l.gradient.is_some() {
                continue;
            }
            let t = (l.start + l.end.min(duration)) / 2.0;
            let at = (l.x.at(t), l.y.at(t));
            let box_ = parse_color(l.content.board().unwrap_or(&l.text_style.background)).filter(|c| c[3] > 160);
            let below = || layers[..i].iter().rev().find_map(|o| ground(o, at, t));
            let Some(under) = box_.or_else(below).or_else(|| parse_color(background)) else { continue };
            let Some(now) = parse_color(color) else { continue };
            if contrast(now, under) < 3.0 {
                let (white, black) = ([255; 4], [17, 17, 17, 255]);
                let better = if contrast(white, under) >= contrast(black, under) { "#ffffff" } else { "#111111" };
                if let Some(color) = layers[i].content.ink_mut() {
                    *color = better.into();
                }
            }
        }
        for l in layers.iter_mut() {
            if let Content::Chart(c) = &mut l.content {
                c.put_brand(&own);
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn design() -> Project {
        let mut p = Project { width: 1000, height: 1000, background: "#2244ee".into(), ..Project::default() };
        let mut add = |content, y: f32| {
            let layer = LayerSpec { content, y: Some(y), ..LayerSpec::default() };
            apply(&mut p, Command::AddLayer { layer }).unwrap();
        };
        let text = |size, color: &str| Content::Text {
            text: "words".into(),
            size,
            color: color.into(),
            font: "Tajawal".into(),
        };
        add(text(120.0, "#ffffff"), 200.0);
        add(Content::Rect { width: 400.0, height: 150.0, color: "#ffcc0080".into(), radius: 0.0 }, 600.0);
        add(Content::Rect { width: 300.0, height: 100.0, color: "#ffcc00".into(), radius: 0.0 }, 600.0);
        add(text(40.0, "#101010"), 600.0);
        apply(&mut p, Command::AddPage { name: None }).unwrap();
        p
    }

    #[test]
    fn a_brand_changes_colours_and_fonts_and_leaves_texts_readable() {
        let mut p = design();
        let brand = Brand {
            colors: vec!["#fff3c0".into(), "#401060".into()],
            title_font: "Lalezar".into(),
            text_font: "Cairo".into(),
        };
        apply(&mut p, Command::ApplyBrand { brand: brand.clone() }).unwrap();
        let first = &p.pages[0];
        assert_eq!((p.background.as_str(), first.background.as_str()), ("#fff3c0", "#fff3c0"));
        let look = |l: &Layer| match &l.content {
            Content::Text { color, font, .. } => (color.clone(), font.clone()),
            Content::Rect { color, .. } => (color.clone(), String::new()),
            _ => unreachable!(),
        };
        let all: Vec<_> = first.layers.iter().map(look).collect();
        // White was lost on the pale ground, and black on the dark button.
        assert_eq!(all[0], ("#111111".into(), "Lalezar".into()));
        assert_eq!((all[1].0.as_str(), all[2].0.as_str()), ("#40106080", "#401060"));
        assert_eq!(all[3], ("#ffffff".into(), "Cairo".into()));
        let once = p.clone();
        apply(&mut p, Command::ApplyBrand { brand }).unwrap();
        assert!(p == once);
    }

    #[test]
    fn a_text_on_a_gradient_is_read_where_it_lies() {
        let mut p = design();
        let first = p.page_ids()[0];
        apply(&mut p, Command::OpenPage { id: first }).unwrap();
        // White at the top, where the first text is, and dark at the bottom.
        let back = Content::Rect { width: 1000.0, height: 1000.0, color: "#2244ee".into(), radius: 0.0 };
        let id = apply(&mut p, Command::AddLayer { layer: LayerSpec { content: back, ..LayerSpec::default() } });
        let id = id.unwrap().unwrap();
        let gradient = Some(Gradient { from: "#22aa44".into(), to: "#2244ee".into(), angle: 90.0 });
        apply(&mut p, Command::SetGradient { id, gradient }).unwrap();
        apply(&mut p, Command::ReorderLayer { id, index: 0 }).unwrap();
        let brand = Brand { colors: vec!["#101a60".into(), "#ffe8a0".into()], ..Brand::default() };
        apply(&mut p, Command::ApplyBrand { brand }).unwrap();
        let Content::Text { color, .. } = &p.layers[1].content else { panic!() };
        assert_eq!(color, "#111111");
    }

    #[test]
    fn only_what_the_brand_has_is_changed() {
        let mut p = design();
        let before = p.clone();
        apply(&mut p, Command::ApplyBrand { brand: Brand::default() }).unwrap();
        assert!(p == before);
        let bad = Brand { colors: vec!["red".into()], ..Brand::default() };
        assert!(apply(&mut p, Command::ApplyBrand { brand: bad }).is_err());
        assert!(p == before);
    }

    #[test]
    fn a_chart_takes_the_brand_and_a_code_keeps_its_own_colours() {
        let mut p = design();
        let chart = Chart {
            names: vec!["a".into()],
            series: vec![Series { name: "s".into(), values: vec![1.0] }],
            board: "#ffffff".into(),
            ink: "#222222".into(),
            ..Chart::default()
        };
        let code = Qr { text: "x".into(), color: "#400000".into(), ..Qr::default() };
        for content in [Content::Chart(chart), Content::Qr(code.clone())] {
            apply(&mut p, Command::AddLayer { layer: LayerSpec { content, ..LayerSpec::default() } }).unwrap();
        }
        let colors = vec!["#fff3c0".into(), "#401060".into()];
        let brand = Brand { colors, title_font: "Lalezar".into(), text_font: "Tajawal".into() };
        apply(&mut p, Command::ApplyBrand { brand }).unwrap();
        let of = |i: usize| &p.layers[p.layers.len() - i].content;
        let Content::Chart(c) = of(2) else { panic!() };
        // The pale one cannot be seen on white.
        assert_eq!((c.colors.as_slice(), c.font.as_str()), (&["#401060".to_string()][..], "Tajawal"));
        assert_eq!(*of(1), Content::Qr(code));
    }
}
