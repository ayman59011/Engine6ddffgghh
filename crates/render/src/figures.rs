//! Draws charts, tables and QR codes.
use crate::{shapes, text::Text};
use studio_core::{contrast, parse_color, Chart, ChartKind, Qr, Series, Table, TextStyle};
use tiny_skia::*;

/// Words in one look, put where they belong.
struct Pen<'a> {
    text: &'a mut Text,
    pix: Pixmap,
    ink: [u8; 4],
    font: &'a str,
    arabic_digits: bool,
}

fn hex([r, g, b, a]: [u8; 4]) -> String {
    format!("#{r:02x}{g:02x}{b:02x}{a:02x}")
}

fn faded([r, g, b, a]: [u8; 4], k: f32) -> [u8; 4] {
    [r, g, b, (a as f32 * k.clamp(0.0, 1.0)) as u8]
}

fn paint([r, g, b, a]: [u8; 4]) -> Paint<'static> {
    let mut paint = Paint { anti_alias: true, ..Paint::default() };
    paint.set_color_rgba8(r, g, b, a);
    paint
}

/// Slows down towards the end.
fn ease(k: f32) -> f32 {
    1.0 - (1.0 - k.clamp(0.0, 1.0)).powi(3)
}

/// How far the `i`th of `n` things is when they start one after another.
fn turn(part: f32, i: usize, n: usize) -> f32 {
    let wait = 0.5 * i as f32 / n.max(1) as f32;
    ease((part - wait) / 0.5)
}

/// Numbers as they are written in Arabic. Points and commas outside numbers stay.
fn arabic(s: &str) -> String {
    let all: Vec<char> = s.chars().collect();
    let digit = |i: Option<usize>| i.and_then(|i| all.get(i)).is_some_and(char::is_ascii_digit);
    let one = |(i, c): (usize, &char)| {
        let (after, before) = (digit(i.checked_sub(1)), digit(Some(i + 1)));
        match c {
            '0'..='9' => char::from_u32('٠' as u32 + *c as u32 - '0' as u32).unwrap_or(*c),
            '%' if after => '٪',
            ',' if after && before => '٬',
            '.' if after && before => '٫',
            _ => *c,
        }
    };
    all.iter().enumerate().map(one).collect()
}

/// A number with its thousands apart and at most `places` digits after the point.
pub fn number(v: f64, places: usize) -> String {
    let fixed = format!("{:.places$}", v.abs());
    let (whole, rest) = fixed.split_once('.').unwrap_or((&fixed, ""));
    let mut out = String::new();
    for (i, c) in whole.chars().enumerate() {
        if i > 0 && (whole.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    let rest = rest.trim_end_matches('0');
    if !rest.is_empty() {
        out = format!("{out}.{rest}");
    }
    if v < 0.0 && out != "0" {
        out.insert(0, '-');
    }
    out
}

/// Digits after the point that the number needs, at most 2.
fn places(v: f64) -> usize {
    let cents = (v.abs() * 100.0).round();
    if cents % 100.0 == 0.0 {
        0
    } else if cents % 10.0 == 0.0 {
        1
    } else {
        2
    }
}

/// Round numbers from below the smallest to above the largest, and the step between them.
fn scale(low: f64, high: f64) -> (f64, f64, f64) {
    let span = (high - low).max(high.abs().max(low.abs()) * 1e-6).max(1e-9);
    let rough = span / 4.0;
    let ten = 10f64.powf(rough.log10().floor());
    let step = [1.0, 2.0, 2.5, 5.0, 10.0].map(|k| k * ten).into_iter().find(|s| *s >= rough * 0.999).unwrap_or(rough);
    ((low / step + 1e-9).floor() * step, (high / step - 1e-9).ceil() * step, step)
}

impl Pen<'_> {
    fn draw(&mut self, words: &str, size: f32, ink: [u8; 4], bold: bool) -> Option<Label> {
        // Too small to be read, or no room at all.
        if words.trim().is_empty() || size.is_nan() || size < 2.0 {
            return None;
        }
        let words = if self.arabic_digits { arabic(words) } else { words.to_string() };
        let style = TextStyle { bold, ..TextStyle::default() };
        let pix = self.text.draw(&words, size, &hex(ink), self.font, &style, usize::MAX)?;
        let pad = (size * 0.25).ceil();
        Some(Label { wide: pix.width() as f32 - 2.0 * pad, pad, pix })
    }

    fn wide(&mut self, words: &str, size: f32) -> f32 {
        self.draw(words, size, self.ink, false).map_or(0.0, |l| l.wide)
    }

    /// Smaller, then shorter, until it is at most so wide.
    fn fit(&mut self, words: &str, size: f32, ink: [u8; 4], bold: bool, most: f32) -> Option<Label> {
        let whole = self.draw(words, size, ink, bold)?;
        if whole.wide <= most {
            return Some(whole);
        }
        let small = (size * most / whole.wide).max(size * 0.7).max(4.0);
        let mut left: Vec<char> = words.trim().chars().collect();
        let mut label = self.draw(words, small, ink, bold)?;
        while label.wide > most && left.len() > 1 {
            let keep = ((left.len() as f32 * most / label.wide) as usize).clamp(1, left.len() - 1);
            left.truncate(keep);
            let short = format!("{}…", left.iter().collect::<String>().trim_end());
            label = self.draw(&short, small, ink, bold)?;
        }
        (label.wide <= most * 1.05).then_some(label)
    }

    /// `side` is the part of the words that is left of `x`; `y` is their middle.
    fn put(&mut self, l: &Label, x: f32, y: f32, side: f32) {
        let left = x - l.wide * side - l.pad;
        let top = y - l.pix.height() as f32 / 2.0;
        self.pix.draw_pixmap(
            left.round() as i32,
            top.round() as i32,
            l.pix.as_ref(),
            &PixmapPaint::default(),
            Transform::identity(),
            None,
        );
    }

    fn fill(&mut self, path: Option<Path>, color: [u8; 4]) {
        if let Some(path) = path {
            self.pix.fill_path(&path, &paint(color), FillRule::Winding, Transform::identity(), None);
        }
    }

    fn line(&mut self, [x, y]: [f32; 2], [to_x, to_y]: [f32; 2], wide: f32, color: [u8; 4]) {
        let mut b = PathBuilder::new();
        b.move_to(x, y);
        b.line_to(to_x, to_y);
        if let Some(path) = b.finish() {
            let stroke = Stroke { width: wide, ..Stroke::default() };
            self.pix.stroke_path(&path, &paint(color), &stroke, Transform::identity(), None);
        }
    }

    /// Takes away what was drawn, or shows the board there again.
    fn clear(&mut self, path: &Path, stroke: Option<f32>, board: &str) {
        let mut paint = paint([0, 0, 0, 255]);
        match parse_color(board) {
            Some([r, g, b, a]) => {
                paint.set_color_rgba8(r, g, b, a);
                paint.blend_mode = BlendMode::Source;
            }
            None => paint.blend_mode = BlendMode::Clear,
        }
        match stroke {
            Some(width) => {
                let stroke = Stroke { width, ..Stroke::default() };
                self.pix.stroke_path(path, &paint, &stroke, Transform::identity(), None);
            }
            None => self.pix.fill_path(path, &paint, FillRule::Winding, Transform::identity(), None),
        }
    }
}

struct Label {
    pix: Pixmap,
    wide: f32,
    pad: f32,
}

/// A bar that is round only at its far end.
fn bar(from: [f32; 2], to: [f32; 2], upright: bool, round: f32) -> Option<Path> {
    // Along the bar, then across it.
    let (a, b, c, d) = if upright { (from[1], to[1], from[0], to[0]) } else { (from[0], to[0], from[1], to[1]) };
    let (long, wide) = ((b - a).abs(), (d - c).abs());
    if long < 0.3 {
        return None;
    }
    let r = round.min(long).min(wide / 2.0);
    let back = if b > a { -r } else { r };
    let k = 0.4477;
    let at = |along: f32, across: f32| if upright { (across, along) } else { (along, across) };
    let mut p = PathBuilder::new();
    let (x, y) = at(a, c);
    p.move_to(x, y);
    let (x, y) = at(b + back, c);
    p.line_to(x, y);
    let ((x1, y1), (x2, y2), (x, y)) = (at(b + back * k, c), at(b, c + r * k), at(b, c + r));
    p.cubic_to(x1, y1, x2, y2, x, y);
    let (x, y) = at(b, d - r);
    p.line_to(x, y);
    let ((x1, y1), (x2, y2), (x, y)) = (at(b, d - r * k), at(b + back * k, d), at(b + back, d));
    p.cubic_to(x1, y1, x2, y2, x, y);
    let (x, y) = at(a, d);
    p.line_to(x, y);
    p.close();
    p.finish()
}

/// A part of a circle from one turn to another, 0 at the top and going right.
fn wedge([x, y]: [f32; 2], r: f32, from: f32, to: f32) -> Option<Path> {
    if to - from < 1e-5 {
        return None;
    }
    let at = |turn: f32| {
        let (sin, cos) = (turn * std::f32::consts::TAU).sin_cos();
        (x + r * sin, y - r * cos)
    };
    let mut b = PathBuilder::new();
    b.move_to(x, y);
    let steps = ((to - from) * 240.0).ceil().max(1.0) as usize;
    for i in 0..=steps {
        let (x, y) = at(from + (to - from) * i as f32 / steps as f32);
        b.line_to(x, y);
    }
    b.close();
    b.finish()
}

fn start<'a>(
    text: &'a mut Text,
    (w, h): (f32, f32),
    (ink, board, font): (&str, &str, &'a str),
    arabic_digits: bool,
    round: f32,
) -> Option<Pen<'a>> {
    let mut pix = Pixmap::new(w.ceil().max(1.0) as u32, h.ceil().max(1.0) as u32)?;
    if let Some(c) = parse_color(board) {
        pix.fill_path(&shapes::rounded(w, h, round)?, &paint(c), FillRule::Winding, Transform::identity(), None);
    }
    Some(Pen { text, pix, ink: parse_color(ink)?, font, arabic_digits })
}

/// A unit that stands before its number.
fn with_unit(n: String, unit: &str) -> String {
    match unit.trim() {
        "" => n,
        u @ ("$" | "€" | "£" | "¥") => n.strip_prefix('-').map_or(format!("{u}{n}"), |n| format!("-{u}{n}")),
        u @ ("%" | "٪" | "°") => format!("{n}{u}"),
        u => format!("{n} {u}"),
    }
}

/// The chart when `part` of its growing has passed.
pub fn chart(text: &mut Text, c: &Chart, part: f32) -> Option<Pixmap> {
    // The letters of a small chart leave room for the rest.
    let c = &Chart { size: c.size.min(c.width / 7.0).min(c.height / 7.0), ..c.clone() };
    let s = c.size;
    let look = (c.ink.as_str(), c.board.as_str(), c.font.as_str());
    let mut pen = start(text, (c.width, c.height), look, c.arabic_digits, s * 0.6)?;
    let edge = if c.board.is_empty() { s * 0.3 } else { s };
    let (w, h) = (c.width.ceil(), c.height.ceil());
    let mut area = [edge, edge, w - edge, h - edge];
    if c.kind.is_round() {
        pie(&mut pen, c, area, part);
        return Some(pen.pix);
    }
    if c.series.len() > 1 {
        let names: Vec<String> = c.series.iter().map(|s| s.name.clone()).collect();
        area[1] += legend(&mut pen, c, &names, area);
    }
    match c.kind {
        ChartKind::Bars => bars(&mut pen, c, area, part),
        _ => upright(&mut pen, c, area, part),
    }
    Some(pen.pix)
}

/// Names of the series in lines at the top. Gives how tall they are.
fn legend(pen: &mut Pen, c: &Chart, names: &[String], area: [f32; 4]) -> f32 {
    let s = c.size * 0.9;
    let (dot, gap) = (s * 0.6, s * 0.4);
    let wide = area[2] - area[0];
    let ink = pen.ink;
    let (mut x, mut y) = (0.0, area[1] + s * 0.7);
    for (i, name) in names.iter().enumerate() {
        let Some(label) = pen.fit(name, s, ink, false, wide - dot - gap) else { continue };
        let own = dot + gap + label.wide;
        if x > 0.0 && x + own > wide {
            (x, y) = (0.0, y + s * 1.6);
        }
        let color = parse_color(&c.color(i)).unwrap_or(ink);
        let left = if c.right_to_left { area[2] - x - dot } else { area[0] + x };
        let mark = shapes::rounded(dot, dot, dot * 0.3);
        pen.fill(mark.and_then(|m| m.transform(Transform::from_translate(left, y - dot / 2.0))), color);
        let (at, side) = if c.right_to_left { (left - gap, 1.0) } else { (left + dot + gap, 0.0) };
        pen.put(&label, at, y, side);
        x += own + s * 1.4;
    }
    y - area[1] + s * 1.5
}

/// The smallest and largest number, with 0 among them.
fn reach(series: &[Series]) -> (f64, f64) {
    let all = || series.iter().flat_map(|s| s.values.iter().copied());
    (all().fold(0.0, f64::min), all().fold(0.0, f64::max))
}

/// Numbers beside an axis, short when they are long.
fn ticks(c: &Chart) -> (f64, f64, Vec<(f64, String)>) {
    let (low, high) = reach(&c.series);
    let (mut from, mut to, step) = scale(low, high);
    if c.kind == ChartKind::Line {
        // A line may start above 0 when all of it is far from there.
        let all = || c.series.iter().flat_map(|s| s.values.iter().copied());
        let (low, high) = (all().fold(f64::MAX, f64::min), all().fold(f64::MIN, f64::max));
        if (low > 0.0 && high - low < low * 0.5) || (high < 0.0 && high - low < -high * 0.5) {
            (from, to, _) = scale(low, high);
            let step = scale(low, high).2;
            return (from, to, named(c, from, to, step));
        }
    }
    if from == to {
        to = from + step;
    }
    (from, to, named(c, from, to, step))
}

fn named(c: &Chart, from: f64, to: f64, step: f64) -> Vec<(f64, String)> {
    let most = from.abs().max(to.abs());
    let (by, mark) = match most {
        m if m >= 1e9 => (1e9, if c.right_to_left { " مليار" } else { "B" }),
        m if m >= 1e6 => (1e6, if c.right_to_left { " مليون" } else { "M" }),
        m if m >= 1e4 => (1e3, if c.right_to_left { " ألف" } else { "K" }),
        _ => (1.0, ""),
    };
    let digits = (0..7).find(|d| ((step / by) * 10f64.powi(*d)).fract().abs() < 1e-6).unwrap_or(6) as usize;
    let count = ((to - from) / step).round().clamp(1.0, 12.0) as usize;
    let all = (0..=count).map(|i| from + step * i as f64);
    all.map(|v| {
        let n = number(v / by, digits);
        let n = if n == "0" { n } else { n + mark };
        (v, if c.unit.trim().chars().count() == 1 { with_unit(n, &c.unit) } else { n })
    })
    .collect()
}

/// Columns and lines: names below and numbers at the side.
fn upright(pen: &mut Pen, c: &Chart, [mut left, mut top, mut right, bottom]: [f32; 4], part: f32) {
    let (s, n) = (c.size, c.names.len());
    let small = s * 0.85;
    let (quiet, faint, strong) = (faded(pen.ink, 0.72), faded(pen.ink, 0.16), faded(pen.ink, 0.45));
    let (low, high, marks) = ticks(c);
    let line = c.kind == ChartKind::Line;
    // When every column says its number, the side is not needed.
    let told = c.values && !line && c.series.len() == 1 && {
        let most = c.series[0].values.iter().map(|v| pen.wide(&said(c, *v, 1.0), small)).fold(0.0, f32::max);
        most <= (right - left) / n as f32 * 1.4
    };
    if !told {
        let wide = marks.iter().map(|m| pen.wide(&m.1, small)).fold(0.0, f32::max) + s * 0.6;
        if c.right_to_left {
            right -= wide;
        } else {
            left += wide;
        }
    }
    if c.values {
        top += s * 1.2;
    } else {
        top += s * 0.5;
    }
    let (low, high) = match reach(&c.series) {
        (least, most) if told && most > least => (least, most),
        _ => (low, high),
    };
    let base = bottom - s * 1.6;
    let negative = low < 0.0;
    let floor = if c.values && negative && !line { base - s * 1.1 } else { base };
    let y = |v: f64| floor - ((v - low) / (high - low)) as f32 * (floor - top);
    let thin = (s * 0.045).max(1.0);
    for (v, name) in &marks {
        let at = y(*v);
        if !told {
            pen.line([left, at], [right, at], thin, if *v == 0.0 { strong } else { faint });
            if let Some(l) = pen.draw(name, small, quiet, false) {
                let (x, side) = if c.right_to_left { (right + s * 0.4, 0.0) } else { (left - s * 0.4, 1.0) };
                pen.put(&l, x, at, side);
            }
        }
    }
    let slot = (right - left) / n as f32;
    let middle = |i: usize| {
        let i = if c.right_to_left { n - 1 - i } else { i };
        left + slot * (i as f32 + 0.5)
    };
    // The names: all of them if they can be read, or every second, third and so on.
    let most = c.names.iter().map(|w| pen.wide(w, s * 0.9)).fold(0.0, f32::max);
    let every = if n <= 12 { 1 } else { ((most * 0.8 / (slot * 0.92)).ceil() as usize).max(1) };
    for (i, name) in c.names.iter().enumerate().step_by(every) {
        if let Some(l) = pen.fit(name, s * 0.9, pen.ink, false, slot * every as f32 * 0.94) {
            let half = l.wide / 2.0;
            let x = middle(i).clamp(half + 1.0, (pen.pix.width() as f32 - half - 1.0).max(half + 1.0));
            pen.put(&l, x, bottom - s * 0.6, 0.5);
        }
    }
    if line {
        return lines(pen, c, &y, &middle, (top, slot), part);
    }
    let count = c.series.len() as f32;
    let gap = (s * 0.08).max(2.0);
    let thick = ((slot * 0.72 - gap * (count - 1.0)) / count).min(s * 3.2).max(1.0);
    let group = thick * count + gap * (count - 1.0);
    // All the numbers are as small as the longest needs.
    let room = if count > 1.0 { thick + gap } else { slot * 1.4 };
    let all = c.series.iter().flat_map(|s| &s.values);
    let most = all.map(|v| pen.wide(&said(c, *v, 1.0), small)).fold(1.0, f32::max);
    let small = small * (room * 0.96 / most).clamp(0.65, 1.0);
    for (k, series) in c.series.iter().enumerate() {
        let color = parse_color(&c.color(k)).unwrap_or(pen.ink);
        for (i, v) in series.values.iter().enumerate() {
            let grown = turn(part, i, n);
            let place = if c.right_to_left { c.series.len() - 1 - k } else { k } as f32;
            let x = middle(i) - group / 2.0 + place * (thick + gap);
            let (from, to) = (y(0.0), y(*v * grown as f64));
            pen.fill(bar([x, from], [x + thick, to], true, s * 0.22), color);
            if c.values && grown > 0.0 {
                let Some(l) = pen.draw(&said(c, *v, grown), small, pen.ink, false) else { continue };
                if l.wide <= room {
                    let up = if *v < 0.0 { s * 0.75 } else { -s * 0.75 };
                    pen.put(&l, x + thick / 2.0, to + up, 0.5);
                }
            }
        }
    }
    pen.line([left, y(0.0)], [right, y(0.0)], thin, strong);
}

/// A number of the chart while it is growing.
fn said(c: &Chart, v: f64, grown: f32) -> String {
    with_unit(number(v * grown as f64, places(v)), &c.unit)
}

fn lines(
    pen: &mut Pen,
    c: &Chart,
    y: &dyn Fn(f64) -> f32,
    middle: &dyn Fn(usize) -> f32,
    (top, slot): (f32, f32),
    part: f32,
) {
    let (s, n) = (c.size, c.names.len());
    let wide = (s * 0.13).max(2.0);
    let reached = ease(part) * (n - 1) as f32;
    let mut ends: Vec<f32> = Vec::new();
    for (k, series) in c.series.iter().enumerate() {
        let color = parse_color(&c.color(k)).unwrap_or(pen.ink);
        let mut points: Vec<[f32; 2]> = Vec::new();
        for i in 0..n {
            let here = [middle(i), y(series.values[i])];
            if i as f32 <= reached {
                points.push(here);
            } else if let Some([x, y]) = points.last().copied() {
                let more = (reached - (i - 1) as f32).clamp(0.0, 1.0);
                points.push([x + (here[0] - x) * more, y + (here[1] - y) * more]);
                break;
            }
        }
        let mut b = PathBuilder::new();
        for (i, [x, y]) in points.iter().enumerate() {
            if i == 0 {
                b.move_to(*x, *y);
            } else {
                b.line_to(*x, *y);
            }
        }
        if let Some(path) = b.finish() {
            pen.pix.stroke_path(&path, &paint(color), &shapes::round(wide), Transform::identity(), None);
        }
        let dot = wide * 1.7;
        let marked = |i: usize| n <= 24 || i == n - 1;
        for i in (0..n).filter(|i| marked(*i) && *i as f32 <= reached + 1e-3) {
            let (cx, cy) = (middle(i), y(series.values[i]));
            if let Some(ring) = PathBuilder::from_circle(cx, cy, dot + wide * 0.6) {
                pen.clear(&ring, None, &c.board);
            }
            pen.fill(PathBuilder::from_circle(cx, cy, dot), color);
        }
        if !c.values {
            continue;
        }
        // All the numbers of one line if there is room, or only its last.
        let all = c.series.len() == 1
            && n <= 16
            && series.values.iter().all(|v| pen.wide(&said(c, *v, 1.0), s * 0.85) < slot * 0.95);
        for i in (0..n).filter(|i| (all || *i == n - 1) && *i as f32 <= reached + 1e-3) {
            let (v, at) = (series.values[i], y(series.values[i]));
            // Below a low point, where the line does not go.
            let dips = all && (i == 0 || series.values[i - 1] > v) && (i == n - 1 || series.values[i + 1] > v) && n > 1;
            let at = if dips { at + s * 0.95 } else { (at - s * 0.95).max(top - s * 1.1) };
            if !all && ends.iter().any(|e| (e - at).abs() < s * 1.1) {
                continue;
            }
            if let Some(l) = pen.draw(&said(c, v, 1.0), s * 0.85, pen.ink, false) {
                ends.push(at);
                let half = l.wide / 2.0;
                let x = middle(i).clamp(half + 1.0, (pen.pix.width() as f32 - half - 1.0).max(half + 1.0));
                pen.put(&l, x, at, 0.5);
            }
        }
    }
}

/// Bars that lie down, with their names at the side where reading begins.
fn bars(pen: &mut Pen, c: &Chart, [left, top, right, mut bottom]: [f32; 4], part: f32) {
    let (s, n) = (c.size, c.names.len());
    let small = s * 0.85;
    let (quiet, faint, strong) = (faded(pen.ink, 0.72), faded(pen.ink, 0.16), faded(pen.ink, 0.45));
    let (low, high, marks) = ticks(c);
    let (least, most) = reach(&c.series);
    let (low, high) = if c.values { (least, if most > least { most } else { least + 1.0 }) } else { (low, high) };
    let names = c.names.iter().map(|w| pen.wide(w, s * 0.95)).fold(0.0, f32::max).min((right - left) * 0.38);
    let said_wide = |pen: &mut Pen, below: bool| {
        let all = c.series.iter().flat_map(|s| &s.values).filter(|v| (**v < 0.0) == below);
        all.map(|v| pen.wide(&said(c, *v, 1.0), small)).fold(0.0, f32::max) + s * 0.5
    };
    let (mut begin, mut end) = (names + s * 0.6, s * 0.3);
    if c.values {
        end = said_wide(pen, false);
        begin += if least < 0.0 { said_wide(pen, true) } else { 0.0 };
    } else {
        bottom -= s * 1.5;
    }
    let long = (right - left - begin - end).max(1.0);
    let x = |v: f64| {
        let along = begin + ((v - low) / (high - low)) as f32 * long;
        if c.right_to_left {
            right - along
        } else {
            left + along
        }
    };
    let thin = (s * 0.045).max(1.0);
    if !c.values {
        for (v, name) in &marks {
            pen.line([x(*v), top], [x(*v), bottom], thin, if *v == 0.0 { strong } else { faint });
            if let Some(l) = pen.draw(name, small, quiet, false) {
                pen.put(&l, x(*v), bottom + s * 0.8, 0.5);
            }
        }
    }
    let count = c.series.len() as f32;
    let slot = (bottom - top) / n as f32;
    let gap = (s * 0.08).max(2.0);
    let thick = ((slot * 0.72 - gap * (count - 1.0)) / count).min(s * 2.2).max(1.0);
    let group = thick * count + gap * (count - 1.0);
    let letters = (slot * 0.62).min(s);
    for (i, name) in c.names.iter().enumerate() {
        let middle = top + slot * (i as f32 + 0.5);
        if let Some(l) = pen.fit(name, letters * 0.95, pen.ink, false, names + 1.0) {
            let (at, side) = if c.right_to_left { (right, 1.0) } else { (left, 0.0) };
            pen.put(&l, at, middle, side);
        }
        let grown = turn(part, i, n);
        for (k, series) in c.series.iter().enumerate() {
            let color = parse_color(&c.color(k)).unwrap_or(pen.ink);
            let v = series.values[i];
            let y = middle - group / 2.0 + k as f32 * (thick + gap);
            let to = x(v * grown as f64);
            pen.fill(bar([x(0.0), y], [to, y + thick], false, s * 0.22), color);
            if c.values && grown > 0.0 {
                let Some(l) = pen.draw(&said(c, v, grown), small.min(thick * 1.1).max(4.0), pen.ink, false) else {
                    continue;
                };
                let ahead = (v >= 0.0) != c.right_to_left;
                let (at, side) = if ahead { (to + s * 0.3, 0.0) } else { (to - s * 0.3, 1.0) };
                pen.put(&l, at, y + thick / 2.0, side);
            }
        }
    }
    pen.line([x(0.0), top], [x(0.0), bottom], thin, strong);
}

/// Parts of a whole with their names beside them, or below on a tall chart.
fn pie(pen: &mut Pen, c: &Chart, [left, top, right, bottom]: [f32; 4], part: f32) {
    let s = c.size;
    let values = &c.series[0].values;
    let mut parts: Vec<(String, f64, String)> =
        c.names.iter().zip(values).enumerate().map(|(i, (n, v))| (n.clone(), v.max(0.0), c.color(i))).collect();
    if parts.len() > 8 {
        // More would be too thin to see and too many colours to tell apart.
        let rest = parts.split_off(7).iter().map(|p| p.1).sum();
        parts.push((if c.right_to_left { "أخرى" } else { "Other" }.into(), rest, "#8a8f9c".into()));
    }
    let whole: f64 = parts.iter().map(|p| p.1).sum();
    let (w, h) = (right - left, bottom - top);
    let beside = w > h * 1.15;
    let row = (s * 1.7).min(if beside { h } else { h * 0.45 } / parts.len() as f32);
    let listed = row * parts.len() as f32;
    let (r, middle, list) = if beside {
        let r = (h / 2.0).min(w * 0.28);
        let gap = s * 1.2;
        let wide = w - 2.0 * r - gap;
        if c.right_to_left {
            (r, [right - r, top + h / 2.0], [left, top + (h - listed) / 2.0, left + wide])
        } else {
            (r, [left + r, top + h / 2.0], [right - wide, top + (h - listed) / 2.0, right])
        }
    } else {
        let r = ((h - listed - s * 0.8) / 2.0).min(w / 2.0).max(1.0);
        (r, [left + w / 2.0, top + r], [left, bottom - listed, right])
    };
    let ring = c.kind == ChartKind::Ring;
    let grown = ease(part);
    let mut at = 0.0;
    let mut edges = Vec::new();
    for (_, v, color) in parts.iter().filter(|_| whole > 0.0) {
        let next = at + (v / whole) as f32;
        let (from, to) = (at, next.min(grown));
        pen.fill(wedge(middle, r, from, to), parse_color(color).unwrap_or(pen.ink));
        if *v > 0.0 && from < grown {
            edges.push(from);
        }
        at = next;
    }
    if edges.len() > 1 {
        for turn in edges {
            let (sin, cos) = (turn * std::f32::consts::TAU).sin_cos();
            let mut b = PathBuilder::new();
            b.move_to(middle[0], middle[1]);
            b.line_to(middle[0] + (r + 2.0) * sin, middle[1] - (r + 2.0) * cos);
            if let Some(edge) = b.finish() {
                pen.clear(&edge, Some((r * 0.015).max(2.0)), &c.board);
            }
        }
    }
    if ring || whole <= 0.0 {
        if whole <= 0.0 {
            pen.fill(wedge(middle, r, 0.0, 1.0), faded(pen.ink, 0.2));
        }
        if let Some(hole) = PathBuilder::from_circle(middle[0], middle[1], r * 0.62) {
            pen.clear(&hole, None, &c.board);
        }
        if c.values && ring {
            let total = said(c, whole, grown);
            // A number is never cut short.
            let wide = pen.draw(&said(c, whole, 1.0), r * 0.36, pen.ink, true).map_or(1.0, |l| l.wide);
            let size = r * 0.36 * (r * 1.02 / wide).min(1.0);
            if let Some(l) = pen.draw(&total, size, pen.ink, true) {
                pen.put(&l, middle[0], middle[1], 0.5);
            }
        }
    }
    let letters = s.min(row * 0.75);
    let (dot, gap) = (letters * 0.6, letters * 0.5);
    let n = parts.len();
    for (i, (name, v, color)) in parts.iter().enumerate() {
        let seen = turn(part, i, n);
        let y = list[1] + row * (i as f32 + 0.5);
        let share = if whole > 0.0 { v / whole * 100.0 } else { 0.0 };
        let share = if share > 0.0 && share < 1.0 { "<1%".into() } else { format!("{share:.0}%") };
        let ink = faded(pen.ink, seen);
        let said = if c.values { pen.draw(&share, letters, ink, true) } else { None };
        let kept = said.as_ref().map_or(0.0, |_| letters * 2.6);
        // The names are not far from their numbers.
        let most = (list[2] - list[0] - dot - gap - kept).max(1.0);
        let label = pen.fit(name, letters, ink, false, most);
        let mut x = dot + gap;
        let place = |x: f32, wide: f32| if c.right_to_left { list[2] - x - wide } else { list[0] + x };
        let mark = shapes::rounded(dot, dot, dot * 0.3);
        let to = Transform::from_translate(place(0.0, dot), y - dot / 2.0);
        pen.fill(mark.and_then(|m| m.transform(to)), faded(parse_color(color).unwrap_or(pen.ink), seen));
        if let Some(l) = said {
            pen.put(&l, place(x, l.wide), y, 0.0);
            x += kept;
        }
        if let Some(l) = label {
            pen.put(&l, place(x, l.wide), y, 0.0);
        }
    }
}

/// How tall a table is.
pub fn table_height(t: &Table) -> f32 {
    (t.rows.len().max(1) as f32 * t.size * 2.1).ceil()
}

pub fn table(text: &mut Text, t: &Table, part: f32) -> Option<Pixmap> {
    let (s, w, h) = (t.size, t.width.ceil(), table_height(t));
    let look = (t.ink.as_str(), t.board.as_str(), t.font.as_str());
    let round = s * 0.5;
    let mut pen = start(text, (t.width, h), look, t.arabic_digits, round)?;
    let (n, tall, pad) = (t.columns(), s * 2.1, s * 0.6);
    // Each column is as wide as its words ask for, and they share what is left.
    let mut wide = vec![s; n];
    for row in &t.rows {
        for (i, cell) in row.iter().enumerate() {
            wide[i] = wide[i].max(pen.wide(cell, s) + pad * 2.0);
        }
    }
    let asked: f32 = wide.iter().sum();
    if asked <= w {
        wide.iter_mut().for_each(|c| *c += (w - asked) / n as f32);
    } else {
        // Only the widest give way.
        let (mut low, mut high) = (0.0, w);
        for _ in 0..30 {
            let most = (low + high) / 2.0;
            if wide.iter().map(|c| c.min(most)).sum::<f32>() > w {
                high = most;
            } else {
                low = most;
            }
        }
        wide.iter_mut().for_each(|c| *c = c.min(low));
    }
    let head = parse_color(&t.color)?;
    let (white, black) = ([255u8; 4], [17, 17, 17, 255]);
    let on_head = if contrast(white, head) >= contrast(black, head).min(3.0) { white } else { black };
    let count = t.rows.len();
    // A column of numbers is lined up at its end.
    let numbers: Vec<bool> = (0..n)
        .map(|i| {
            let mut cells = t.rows.iter().skip(t.header as usize).filter_map(|r| r.get(i)).filter(|c| !c.is_empty());
            let is = |c: &String| !c.chars().any(char::is_alphabetic) && c.chars().any(char::is_numeric);
            cells.clone().next().is_some() && cells.all(is)
        })
        .collect();
    for (j, row) in t.rows.iter().enumerate() {
        let seen = turn(part, j, count);
        let first = t.header && j == 0;
        let y = j as f32 * tall;
        if first {
            // Round above, where the board is round.
            let (left, right, low) = (0.0, w, tall);
            let mut b = PathBuilder::new();
            b.move_to(left, low);
            b.line_to(left, round);
            b.quad_to(left, 0.0, round, 0.0);
            b.line_to(right - round, 0.0);
            b.quad_to(right, 0.0, right, round);
            b.line_to(right, low);
            b.close();
            pen.fill(b.finish(), faded(head, seen));
        } else if j > 1 || !t.header && j > 0 {
            let thin = (s * 0.045).max(1.0);
            pen.line([pad, y], [w - pad, y], thin, faded(pen.ink, 0.16 * seen));
        }
        let mut x = 0.0;
        for (i, wide) in wide.iter().enumerate() {
            let ink = faded(if first { on_head } else { pen.ink }, seen);
            let label = row.get(i).and_then(|cell| pen.fit(cell, s, ink, first, wide - pad * 2.0));
            if let Some(l) = label {
                // Where reading ends, for numbers.
                let (near, far) = (x + pad, x + wide - pad);
                let (at, side) = if numbers[i] { (far, 1.0) } else { (near, 0.0) };
                let slide = (1.0 - seen) * s * 0.4;
                if t.right_to_left {
                    pen.put(&l, w - at, y + tall / 2.0 + slide, 1.0 - side);
                } else {
                    pen.put(&l, at, y + tall / 2.0 + slide, side);
                }
            }
            x += wide;
        }
    }
    Some(pen.pix)
}

/// The code with the empty edge that readers need. Every square is a whole number of pixels.
pub fn qr(q: &Qr) -> Option<Pixmap> {
    use qrcodegen::{QrCode, QrCodeEcc};
    if q.text.is_empty() {
        // Nothing is written yet, and a code of nothing would look finished.
        return shapes::fill(q.size, q.size, &q.back, shapes::rounded(q.size, q.size, 0.0)?);
    }
    let code = QrCode::encode_text(&q.text, QrCodeEcc::Medium)
        .or_else(|_| QrCode::encode_text(&q.text, QrCodeEcc::Low))
        .ok()?;
    const EDGE: i32 = 4;
    let side = q.size.ceil().max(1.0) as u32;
    let count = code.size() + EDGE * 2;
    let mut pix = Pixmap::new(side, side)?;
    let [r, g, b, a] = parse_color(&q.back)?;
    pix.fill(Color::from_rgba8(r, g, b, a));
    let dark = Paint { anti_alias: false, ..paint(parse_color(&q.color)?) };
    let at = |i: i32| ((i + EDGE) as f32 * side as f32 / count as f32).round();
    for y in 0..code.size() {
        for x in (0..code.size()).filter(|x| code.get_module(*x, y)) {
            let square = Rect::from_ltrb(at(x), at(y), at(x + 1).max(at(x) + 1.0), at(y + 1).max(at(y) + 1.0))?;
            pix.fill_rect(square, &dark, Transform::identity(), None);
        }
    }
    Some(pix)
}
