use crate::style;
use cosmic_text::{Align, Attrs, Buffer, Family, FontSystem, Metrics, Shaping, SwashCache, Weight};
use studio_core::{parse_color, Reveal, TextStyle};
use tiny_skia::{Pixmap, PremultipliedColorU8};

/// Arabic and Latin fonts built in, so text looks the same on every computer.
/// System fonts can be named too.
pub const BUILT_IN: [&[u8]; 5] = [
    include_bytes!("../../../assets/Cairo.ttf"),
    include_bytes!("../../../assets/Tajawal-Regular.ttf"),
    include_bytes!("../../../assets/Amiri-Regular.ttf"),
    include_bytes!("../../../assets/Lalezar-Regular.ttf"),
    include_bytes!("../../../assets/ReemKufi.ttf"),
];

pub struct Text {
    fonts: FontSystem,
    cache: SwashCache,
    added: crate::fonts::Loaded,
    /// The words of the text that was drawn last.
    pub words: Vec<Word>,
}

impl Text {
    pub fn new() -> Self {
        let mut fonts = FontSystem::new();
        for font in BUILT_IN {
            fonts.db_mut().load_font_data(font.to_vec());
        }
        Self { fonts, cache: SwashCache::new(), added: Default::default(), words: Vec::new() }
    }

    /// Draws the text with its letters up to byte `shown`; the size is that of the whole text.
    pub fn draw(
        &mut self,
        text: &str,
        size: f32,
        color: &str,
        font: &str,
        st: &TextStyle,
        shown: usize,
    ) -> Option<Pixmap> {
        let [r, g, b, a] = parse_color(color)?;
        self.added.update(self.fonts.db_mut());
        // The default height leaves room for Amiri's marks.
        let line = size * st.line_height;
        let mut buffer = Buffer::new(&mut self.fonts, Metrics::new(size, line));
        let family = if font.is_empty() { "Cairo" } else { font };
        // These two hold every weight in one file. Letters of fonts without a bold are thickened below.
        let has_bold = matches!(family, "Cairo" | "Reem Kufi")
            || self
                .fonts
                .db()
                .faces()
                .any(|f| f.weight >= Weight::SEMIBOLD && f.families.iter().any(|n| n.0 == family));
        let weight = if st.bold && has_bold { Weight::BOLD } else { Weight::NORMAL };
        let attrs = Attrs::new().family(Family::Name(family)).weight(weight);
        buffer.set_text(text, &attrs, Shaping::Advanced, None);
        buffer.shape_until_scroll(&mut self.fonts, false);
        let width = buffer.layout_runs().map(|r| r.line_w).fold(1.0, f32::max).ceil();
        // Lay out again inside the widest line so that the lines can be aligned.
        buffer.set_size(Some(width + 1.0), None);
        for l in &mut buffer.lines {
            l.set_align(Some(match st.align {
                studio_core::Align::Left => Align::Left,
                studio_core::Align::Center => Align::Center,
                studio_core::Align::Right => Align::Right,
            }));
        }
        buffer.shape_until_scroll(&mut self.fonts, false);
        let height = buffer.layout_runs().count().max(1) as f32 * line;
        let pad = edge(size, st);
        self.words = words_of(&buffer, pad);
        let mut pixmap = Pixmap::new((width + pad * 2.0) as u32, (height + pad * 2.0) as u32)?;
        let (pw, ph) = (pixmap.width() as i32, pixmap.height() as i32);
        let pixels = pixmap.pixels_mut();
        // Where each line of the text starts, as glyphs count from their own line.
        let starts: Vec<usize> =
            text.split('\n').scan(0, |at, l| Some(std::mem::replace(at, *at + l.len() + 1))).collect();
        for run in buffer.layout_runs() {
            let first = starts.get(run.line_i).copied().unwrap_or(0);
            for glyph in run.glyphs.iter().filter(|g| first + g.start < shown) {
                let at = glyph.physical((pad, run.line_y + pad), 1.0);
                let base = cosmic_text::Color::rgba(r, g, b, a);
                self.cache.with_pixels(&mut self.fonts, at.cache_key, base, |x, y, c| {
                    // It says how much of the pixel the letter covers, without the colour's own opacity.
                    let seen = (c.a() as u32 * a as u32 + 127) / 255;
                    let c = cosmic_text::Color::rgba(c.r(), c.g(), c.b(), seen as u8);
                    let (x, y) = (x + at.x, y + at.y);
                    if x >= 0 && y >= 0 && x < pw && y < ph && c.a() > 0 {
                        let dst = &mut pixels[(y * pw + x) as usize];
                        *dst = over(c, *dst);
                    }
                });
            }
        }
        if st.bold && !has_bold {
            return Some(style::outline(&pixmap, size * 0.02, [r, g, b, a]));
        }
        Some(pixmap)
    }
}

/// Empty pixels around the letters in the picture of a text. Tight lines need more room at the top and bottom,
/// where letters leave their line.
pub fn edge(size: f32, st: &TextStyle) -> f32 {
    (size * (0.25 + (1.7 - st.line_height).max(0.0) / 2.0)).ceil()
}

/// A word and where it is in the picture of its text, in pixels: its left and right ends and its line.
#[derive(Clone, Debug)]
pub struct Word {
    pub text: String,
    pub left: f32,
    pub right: f32,
    pub line: f32,
    /// The last of its line.
    pub last: bool,
}

/// In the order in which they are read.
fn words_of(buffer: &Buffer, pad: f32) -> Vec<Word> {
    let mut out: Vec<Word> = Vec::new();
    for run in buffer.layout_runs() {
        let mut at = 0;
        for text in run.text.split_whitespace() {
            let start = at + run.text[at..].find(text).unwrap_or(0);
            at = start + text.len();
            let (mut left, mut right) = (f32::MAX, f32::MIN);
            for g in run.glyphs.iter().filter(|g| g.start < at && g.end > start) {
                (left, right) = (left.min(g.x), right.max(g.x + g.w));
            }
            if left < right {
                out.push(Word {
                    text: text.into(),
                    left: left + pad,
                    right: right + pad,
                    line: run.line_y + pad,
                    last: false,
                });
            }
        }
        if let Some(word) = out.last_mut() {
            word.last = true;
        }
    }
    out
}

/// Byte up to which the text shows when `part` of its reveal has passed.
pub fn shown(text: &str, reveal: Reveal, part: f32) -> usize {
    if part >= 1.0 {
        return usize::MAX;
    }
    let ends: Vec<usize> = match reveal {
        Reveal::None => return usize::MAX,
        Reveal::Letters => text.char_indices().map(|(i, c)| i + c.len_utf8()).collect(),
        Reveal::Words => {
            let mut ends: Vec<usize> = text.char_indices().filter(|(_, c)| c.is_whitespace()).map(|(i, _)| i).collect();
            ends.push(text.len());
            ends
        }
    };
    match (part * ends.len() as f32) as usize {
        0 => 0,
        n => ends[n - 1],
    }
}

fn over(src: cosmic_text::Color, dst: PremultipliedColorU8) -> PremultipliedColorU8 {
    let a = src.a() as u32;
    let mix = |s: u8, d: u8| ((s as u32 * a + d as u32 * (255 - a) + 127) / 255) as u8;
    let alpha = (a + (dst.alpha() as u32 * (255 - a) + 127) / 255).min(255) as u8;
    let channel = |s, d| mix(s, d).min(alpha);
    PremultipliedColorU8::from_rgba(
        channel(src.r(), dst.red()),
        channel(src.g(), dst.green()),
        channel(src.b(), dst.blue()),
        alpha,
    )
    .unwrap_or(dst)
}
