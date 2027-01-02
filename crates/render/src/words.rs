//! The words that can be read on a page and where they are, so that a PDF can hold them as text.
use crate::{text::Word, Renderer};
use studio_core::*;
use tiny_skia::{Pixmap, Point, Transform};

/// A word on the canvas, in its pixels.
#[derive(Clone, Debug)]
pub struct Placed {
    pub text: String,
    /// Where the word begins on its line: at its right end in Arabic.
    pub start: [f32; 2],
    /// From there to its other end.
    pub along: [f32; 2],
    /// As long as the letters are tall.
    pub up: [f32; 2],
    /// The last of its line.
    pub last: bool,
}

pub(crate) fn right_to_left(word: &str) -> bool {
    word.chars().any(|c| matches!(c, '\u{590}'..='\u{8ff}' | '\u{fb1d}'..='\u{fdff}' | '\u{fe70}'..='\u{feff}'))
}

/// Left, top, right and bottom around a word.
fn bounds(w: &Word, size: f32) -> [f32; 4] {
    [w.left, w.line - size, w.right, w.line + size * 0.4]
}

/// Pixels of a picture between these sides for which `f` holds.
fn count(pix: &Pixmap, [l, t, r, b]: [f32; 4], f: impl Fn(usize) -> bool) -> f32 {
    let (w, h) = (pix.width(), pix.height());
    let (x, y) = (l.max(0.0) as u32..(r.ceil().max(0.0) as u32).min(w), t.max(0.0) as u32..(b.ceil() as u32).min(h));
    y.flat_map(|y| x.clone().map(move |x| (y * w + x) as usize)).filter(|i| f(*i)).count() as f32
}

impl Renderer {
    /// Words that are seen at `t` seconds. What is covered, rubbed out or made unreadable is left out, so that
    /// nobody can copy what the author has hidden. So is text that leans into the depth.
    pub(crate) fn readable(&mut self, p: &Project, t: f32) -> Result<Vec<Placed>, String> {
        let zoom = (2000.0 / p.width.max(p.height) as f32).min(1.0);
        let mut whole = None;
        let mut out = Vec::new();
        for l in p.layers.iter().filter(|l| l.active(t)) {
            let Content::Text { text, size, color, font } = &l.content else { continue };
            let blurred = l.effects.iter().any(|e| matches!(e, Effect::Blur { .. } | Effect::Pixelate { .. }));
            if l.text_path.is_some() || p.in_space(l) || l.flip_x || l.flip_y || blurred {
                continue;
            }
            let Some(pix) = self.text.draw(text, *size, color, font, &l.text_style, usize::MAX) else { continue };
            let words = std::mem::take(&mut self.text.words);
            if whole.is_none() {
                whole = Some(self.frame(p, t, zoom)?);
            }
            let Some(whole) = &whole else { continue };
            let mut others = p.clone();
            others.layers.retain(|o| o.id != l.id);
            let without = self.frame(&others, t, zoom)?;
            let differs = |i: usize| {
                let (a, b) = (&whole.data()[i * 4..i * 4 + 3], &without.data()[i * 4..i * 4 + 3]);
                a.iter().zip(b).any(|(a, b)| a.abs_diff(*b) > 12)
            };
            let scale = l.scale.at(t);
            let whole_scale = scale * crate::along(p, l, t).get_scale().0;
            // A picture that was cut is placed by the middle of what is left.
            let side = |size: u32, a: f32, b: f32| -(size as f32) * (a + 1.0 - b) / 2.0;
            let place = Transform::from_translate(
                side(pix.width(), l.crop.left, l.crop.right),
                side(pix.height(), l.crop.top, l.crop.bottom),
            )
            .post_scale(scale, scale)
            .post_rotate(l.rotation.at(t))
            .post_translate(l.x.at(t), l.y.at(t))
            .post_concat(crate::along(p, l, t));
            let map = |x: f32, y: f32| {
                let mut at = Point::from_xy(x, y);
                place.map_point(&mut at);
                [at.x, at.y]
            };
            for w in words {
                let [left, top, right, bottom] = bounds(&w, *size);
                let corners = [map(left, top), map(right, top), map(left, bottom), map(right, bottom)];
                let most =
                    |i: usize, f: fn(f32, f32) -> f32| corners.iter().map(|c| c[i] * zoom).reduce(f).unwrap_or(0.0);
                let seen =
                    count(whole, [most(0, f32::min), most(1, f32::min), most(0, f32::max), most(1, f32::max)], differs);
                let drawn = count(&pix, [left, top, right, bottom], |i| pix.data()[i * 4 + 3] > 64);
                if drawn == 0.0 || seen < 0.6 * drawn * (whole_scale * zoom).powi(2) {
                    continue;
                }
                let (a, b) = if right_to_left(&w.text) { (right, left) } else { (left, right) };
                let (start, end, above) = (map(a, w.line), map(b, w.line), map(a, w.line - size));
                let from = |p: [f32; 2]| [p[0] - start[0], p[1] - start[1]];
                out.push(Placed { text: w.text, start, along: from(end), up: from(above), last: w.last });
            }
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_are_where_they_are_drawn() {
        let mut p = Project { width: 1000, height: 1000, background: "#ffffff".into(), ..Project::default() };
        let words = |t: &str| Content::Text { text: t.into(), size: 50.0, color: "#112233".into(), font: "".into() };
        for (t, y) in [("Hello wide world", 300.0), ("مرحبا بكم", 700.0)] {
            let layer = LayerSpec { content: words(t), y: Some(y), ..Default::default() };
            apply(&mut p, Command::AddLayer { layer }).unwrap();
        }
        let all = Renderer::new(".").readable(&p, 0.0).unwrap();
        let word = |t: &str| all.iter().find(|w| w.text == t).unwrap();
        let (hello, world) = (word("Hello"), word("world"));
        assert!((hello.start[0] - 300.0).abs() < 40.0 && (hello.start[1] - 320.0).abs() < 25.0, "{hello:?}");
        assert!(hello.along[0] > 80.0 && hello.along[1] == 0.0 && world.start[0] > 550.0 && world.last);
        // Arabic begins on the right and goes to the left.
        let (first, second) = (word("مرحبا"), word("بكم"));
        assert!(first.start[0] > 550.0 && first.along[0] < -50.0, "{first:?}");
        assert!(second.start[0] < first.start[0] + first.along[0], "{second:?}");
    }
}
