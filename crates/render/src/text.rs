use cosmic_text::{Align, Attrs, Buffer, Family, FontSystem, Metrics, Shaping, SwashCache};
use studio_core::parse_color;
use tiny_skia::{Pixmap, PremultipliedColorU8};

/// Arabic and Latin fonts built in, so text looks the same on every computer.
/// System fonts can be named too.
const BUILT_IN: [&[u8]; 5] = [
    include_bytes!("../../../assets/Cairo.ttf"),
    include_bytes!("../../../assets/Tajawal-Regular.ttf"),
    include_bytes!("../../../assets/Amiri-Regular.ttf"),
    include_bytes!("../../../assets/Lalezar-Regular.ttf"),
    include_bytes!("../../../assets/ReemKufi.ttf"),
];

pub struct Text {
    fonts: FontSystem,
    cache: SwashCache,
}

impl Text {
    pub fn new() -> Self {
        let mut fonts = FontSystem::new();
        for font in BUILT_IN {
            fonts.db_mut().load_font_data(font.to_vec());
        }
        Self { fonts, cache: SwashCache::new() }
    }

    pub fn draw(&mut self, text: &str, size: f32, color: &str, font: &str) -> Option<Pixmap> {
        let [r, g, b, a] = parse_color(color)?;
        // Amiri's marks need the most room.
        let line = size * 1.7;
        let mut buffer = Buffer::new(&mut self.fonts, Metrics::new(size, line));
        let attrs = Attrs::new().family(Family::Name(if font.is_empty() { "Cairo" } else { font }));
        buffer.set_text(text, &attrs, Shaping::Advanced, None);
        buffer.shape_until_scroll(&mut self.fonts, false);
        let width = buffer.layout_runs().map(|r| r.line_w).fold(1.0, f32::max).ceil();
        // Lay out again inside the widest line so that the lines are centred.
        buffer.set_size(Some(width + 1.0), None);
        for l in &mut buffer.lines {
            l.set_align(Some(Align::Center));
        }
        buffer.shape_until_scroll(&mut self.fonts, false);
        let height = buffer.layout_runs().count().max(1) as f32 * line;
        let pad = (size * 0.25).ceil();
        let mut pixmap = Pixmap::new((width + pad * 2.0) as u32, (height + pad * 2.0) as u32)?;
        let (pw, ph, pad) = (pixmap.width() as i32, pixmap.height() as i32, pad as i32);
        let pixels = pixmap.pixels_mut();
        buffer.draw(&mut self.fonts, &mut self.cache, cosmic_text::Color::rgba(r, g, b, a), |x, y, w, h, c| {
            for yy in y + pad..y + pad + h as i32 {
                for xx in x + pad..x + pad + w as i32 {
                    if xx >= 0 && yy >= 0 && xx < pw && yy < ph && c.a() > 0 {
                        let dst = &mut pixels[(yy * pw + xx) as usize];
                        *dst = over(c, *dst);
                    }
                }
            }
        });
        Some(pixmap)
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
