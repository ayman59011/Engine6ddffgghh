//! Ready designs for videos, posts and slides. Each fits a canvas of any shape: sizes follow its shorter side.
use crate::command::add_layer;
use crate::*;

/// What a design says besides its title, in Arabic and in English. More lines can be given with the command.
pub fn lines(name: &str) -> &'static [(&'static str, &'static str)] {
    match name {
        "news" => &[("عاجل", "BREAKING")],
        "chapter" => &[("1", "1")],
        "follow" => &[("تابعني", "Follow")],
        "sale" => &[("50%", "50%"), ("لفترة محدودة", "For a short time"), ("اطلب الآن", "Order now")],
        "product" => &[("جديد", "New"), ("السعر 99", "$99"), ("متوفر الآن", "Available now")],
        "event" => &[("25", "25"), ("يناير", "January"), ("الساعة 8 مساءً · القاعة الكبرى", "8 pm · Main hall")],
        "hiring" => &[("نوظّف الآن", "We are hiring"), ("أرسل سيرتك الذاتية", "Send your CV")],
        "tip" => &[("نصيحة اليوم", "Tip of the day")],
        "congrats" => &[("مبارك!", "Congratulations!")],
        "greeting" => &[("كل عام وأنتم بخير", "Best wishes to you all")],
        "slide_title" => &[("اسم المقدّم", "Name of the speaker")],
        "slide_points" => &[
            ("النقطة الأولى", "The first point"),
            ("النقطة الثانية", "The second point"),
            ("النقطة الثالثة", "The third point"),
        ],
        "slide_compare" => &[
            ("قبل", "Before"),
            ("الوضع الحالي", "How it is now"),
            ("بعد", "After"),
            ("ما نريد الوصول إليه", "Where we want to be"),
        ],
        "slide_number" => &[("85%", "85%")],
        "slide_end" => &[("أسئلتكم", "Your questions")],
        _ => &[],
    }
}

struct Board<'a> {
    p: &'a mut Project,
    w: f32,
    h: f32,
    d: f32,
}

impl Board<'_> {
    fn put(&mut self, content: Content, x: f32, y: f32) -> Result<u64, String> {
        add_layer(self.p, LayerSpec { content, x: Some(x), y: Some(y), ..LayerSpec::default() })
    }

    fn rect(&mut self, x: f32, y: f32, size: (f32, f32), color: &str, radius: f32) -> Result<u64, String> {
        self.put(Content::Rect { width: size.0, height: size.1, color: color.into(), radius }, x, y)
    }

    fn circle(&mut self, x: f32, y: f32, size: f32, color: &str) -> Result<u64, String> {
        self.put(Content::Ellipse { width: size, height: size, color: color.into() }, x, y)
    }

    /// Text that is made smaller when it would be wider than `room`.
    fn text(&mut self, text: &str, at: (f32, f32), size: f32, room: f32, look: (&str, &str)) -> Result<u64, String> {
        let longest = text.lines().map(|l| l.chars().count()).max().unwrap_or(1).max(1) as f32;
        // Letters are about half as wide as the size of the text.
        let size = size.min(room / (longest * 0.55)).max(4.0);
        let content = Content::Text { text: text.into(), size, color: look.0.into(), font: look.1.into() };
        self.put(content, at.0, at.1)
    }

    /// Like `text`, but in two lines when one would be too small.
    fn title(&mut self, text: &str, at: (f32, f32), size: f32, room: f32, look: (&str, &str)) -> Result<u64, String> {
        let count = text.chars().count();
        if text.contains('\n') || count as f32 * 0.55 * size * 0.75 <= room {
            return self.text(text, at, size, room, look);
        }
        // Broken at the space nearest to the middle.
        let spaces = text.char_indices().enumerate().filter(|(_, (_, c))| *c == ' ');
        let Some((_, (i, _))) = spaces.min_by_key(|(n, _)| n.abs_diff(count / 2)) else {
            return self.text(text, at, size, room, look);
        };
        let id = self.text(&format!("{}\n{}", &text[..i], &text[i + 1..]), at, size * 0.8, room, look)?;
        self.change(id, |l| l.text_style.line_height = 1.25);
        Ok(id)
    }

    fn change(&mut self, id: u64, change: impl FnOnce(&mut Layer)) {
        if let Some(l) = self.p.layers.iter_mut().find(|l| l.id == id) {
            change(l);
        }
    }

    fn bold(&mut self, id: u64) {
        self.change(id, |l| l.text_style.bold = true);
    }

    fn fade_colors(&mut self, id: u64, from: &str, to: &str, angle: f32) {
        self.change(id, |l| l.gradient = Some(Gradient { from: from.into(), to: to.into(), angle }));
    }

    /// Shows a layer after part `late` (0 to 1) of the first second, in the given way.
    fn enter(&mut self, id: u64, kind: TransitionKind, late: f32) {
        let second = self.d.min(4.0) / 4.0;
        self.change(id, |l| {
            l.start = late * second;
            l.transition_in = Some(Transition { kind, seconds: 0.6 * second });
        });
    }

    /// Fills the whole canvas, one colour into another.
    fn back(&mut self, from: &str, to: &str, angle: f32) -> Result<(), String> {
        let (w, h) = (self.w, self.h);
        self.p.background = from.into();
        let id = self.rect(w / 2.0, h / 2.0, (w, h), from, 0.0)?;
        self.fade_colors(id, from, to, angle);
        Ok(())
    }

    fn particles(&mut self, kind: ParticleKind, color: &str, amount: f32) -> Result<u64, String> {
        let (width, height, color) = (self.w, self.h, color.to_string());
        let p = Particles { kind, width, height, color, amount, speed: 0.6, ..Particles::default() };
        self.put(Content::Particles(p), width / 2.0, height / 2.0)
    }

    /// A rounded button with words on it.
    fn button(
        &mut self,
        words: &str,
        at: (f32, f32),
        size: f32,
        colors: (&str, &str),
        late: f32,
    ) -> Result<(), String> {
        let wide = (words.chars().count() as f32 * size * 0.55 + size * 2.0).min(self.w * 0.9);
        let b = self.rect(at.0, at.1, (wide, size * 2.1), colors.0, size * 1.05)?;
        let t = self.text(words, at, size, wide - size, (colors.1, ""))?;
        self.bold(t);
        for id in [b, t] {
            self.enter(id, TransitionKind::SlideUp, late);
        }
        Ok(())
    }
}

/// Builds the design on an empty project, or returns false when there is none of this name.
pub(crate) fn build(p: &mut Project, name: &str, title: &str, more: &[String]) -> Result<bool, String> {
    let arabic = title.chars().any(|c| matches!(c, '\u{600}'..='\u{6ff}'));
    let usual = lines(name);
    let line = |i: usize| -> &str {
        let usual = usual.get(i).map_or("", |l| if arabic { l.0 } else { l.1 });
        more.get(i).map_or(usual, |m| m.as_str())
    };
    let (w, h, d) = (p.width as f32, p.height as f32, p.duration);
    let u = w.min(h);
    let (cx, cy) = (w / 2.0, h / 2.0);
    // Reading starts on the right in Arabic.
    let side = if arabic { 1.0 } else { -1.0 };
    let b = &mut Board { p, w, h, d };
    use TransitionKind::*;
    const WHITE: &str = "#ffffff";
    // Slides stand still, as a page is seen from its first moment.
    match name {
        "news" => {
            let (tall, y) = (u * 0.13, h - u * 0.14);
            let bar = b.rect(cx, y, (w, tall), "#f4f5f7", 0.0)?;
            let wide = (u * 0.3).min(w * 0.3);
            let x = cx + side * (w - wide) / 2.0;
            let label = b.rect(x, y, (wide, tall), "#d0021b", 0.0)?;
            let word = b.text(line(0), (x, y), tall * 0.5, wide * 0.75, (WHITE, ""))?;
            let words = b.text(title, (cx - side * wide / 2.0, y), tall * 0.46, (w - wide) * 0.92, ("#14161c", ""))?;
            b.bold(word);
            b.bold(words);
            for (id, late) in [(bar, 0.0), (label, 0.15), (word, 0.15), (words, 0.4)] {
                let kind = if id == words { Fade } else { SlideUp };
                b.enter(id, kind, late);
            }
        }
        "chapter" => {
            b.back("#101322", "#232a4d", 60.0)?;
            let n = b.text(line(0), (cx, cy - u * 0.19), u * 0.55, w * 0.8, (WHITE, "Lalezar"))?;
            b.change(n, |l| l.opacity = Track::fixed(0.16));
            let t = b.title(title, (cx, cy), u * 0.13, w * 0.86, (WHITE, ""))?;
            let bar = b.rect(cx, cy + u * 0.18, (u * 0.22, u * 0.014), "#ffb703", u * 0.007)?;
            b.bold(t);
            b.enter(n, Zoom, 0.0);
            b.enter(t, SlideUp, 0.25);
            b.enter(bar, Wipe, 0.6);
        }
        "hook" => {
            let id = b.title(title, (cx, cy), u * 0.15, w * 0.84, ("#14161c", "Lalezar"))?;
            b.change(id, |l| {
                l.text_style.background = "#ffd60a".into();
                l.text_style.line_height = 1.4;
                l.motion = Some(Motion { kind: MotionKind::Pulse, amount: 0.12, speed: 0.8 });
            });
            b.enter(id, Bounce, 0.0);
        }
        "follow" => {
            let (tall, y) = (u * 0.15, h - u * 0.2);
            let wide = (u * 0.85).min(w * 0.92);
            let card = b.rect(cx, y, (wide, tall), WHITE, tall / 2.0)?;
            let face = b.circle(cx + side * (wide - tall) / 2.0, y, tall * 0.78, "#ff6a4d")?;
            b.fade_colors(face, "#f72585", "#ffb703", 45.0);
            let push = wide * 0.27;
            let x = cx - side * (wide / 2.0 - push / 2.0 - tall * 0.14);
            let button = b.rect(x, y, (push, tall * 0.68), "#1d72f3", tall * 0.34)?;
            let word = b.text(line(0), (x, y), tall * 0.32, push * 0.8, (WHITE, ""))?;
            let middle = cx + side * (push + tall * 0.14 - tall * 0.9) / 2.0;
            let name = b.text(title, (middle, y), tall * 0.34, wide - push - tall * 1.3, ("#14161c", ""))?;
            b.bold(word);
            b.bold(name);
            for id in [card, face, button, word, name] {
                b.enter(id, SlideUp, 0.0);
            }
            b.change(button, |l| l.motion = Some(Motion { kind: MotionKind::Pulse, amount: 0.15, speed: 1.0 }));
        }
        "sale" => {
            b.back("#e5383b", "#ff8f1f", 60.0)?;
            let star = b.put(
                Content::Shape { kind: ShapeKind::Star, width: u * 1.5, height: u * 1.5, color: "#ffffff1c".into() },
                cx,
                cy,
            )?;
            b.change(star, |l| l.motion = Some(Motion { kind: MotionKind::Spin, amount: 1.0, speed: 0.05 }));
            let t = b.title(title, (cx, cy - u * 0.33), u * 0.09, w * 0.86, (WHITE, ""))?;
            let n = b.text(line(0), (cx, cy - u * 0.05), u * 0.38, w * 0.9, (WHITE, "Lalezar"))?;
            let s = b.text(line(1), (cx, cy + u * 0.18), u * 0.06, w * 0.86, ("#fff3d6", ""))?;
            b.bold(t);
            b.change(n, |l| {
                l.style = Style {
                    shadow_y: u * 0.012,
                    shadow_blur: u * 0.02,
                    shadow_color: "#00000055".into(),
                    ..Style::default()
                }
            });
            b.enter(t, SlideDown, 0.0);
            b.enter(n, Bounce, 0.2);
            b.enter(s, Fade, 0.5);
            b.button(line(2), (cx, cy + u * 0.35), u * 0.055, (WHITE, "#d62828"), 0.7)?;
        }
        "product" => {
            b.back("#f6f1ea", "#e7dccb", 90.0)?;
            // The user puts a picture of the thing over the circle.
            let plate = b.circle(cx, cy - u * 0.12, u * 0.52, "#ffffff")?;
            b.change(plate, |l| {
                l.style = Style {
                    shadow_y: u * 0.02,
                    shadow_blur: u * 0.05,
                    shadow_color: "#00000033".into(),
                    ..Style::default()
                }
            });
            let t = b.text(title, (cx, cy + u * 0.22), u * 0.085, w * 0.86, ("#2b2118", ""))?;
            let s = b.text(line(2), (cx, cy + u * 0.3), u * 0.045, w * 0.8, ("#8a7763", ""))?;
            b.bold(t);
            let badge = (cx + u * 0.22, cy - u * 0.32);
            let round = b.circle(badge.0, badge.1, u * 0.17, "#2b2118")?;
            let word = b.text(line(0), badge, u * 0.055, u * 0.14, (WHITE, ""))?;
            b.bold(word);
            b.enter(plate, Zoom, 0.0);
            b.enter(t, SlideUp, 0.3);
            b.enter(s, Fade, 0.5);
            b.enter(round, Bounce, 0.5);
            b.enter(word, Bounce, 0.5);
            b.button(line(1), (cx, cy + u * 0.415), u * 0.05, ("#c8553d", WHITE), 0.7)?;
        }
        "event" => {
            b.back("#2d1e6b", "#7b2ff7", 60.0)?;
            b.particles(ParticleKind::Dust, "#ffffff", 0.25)?;
            let (card, y) = (u * 0.3, cy - u * 0.2);
            let page = b.rect(cx, y, (card, card), WHITE, u * 0.03)?;
            let top = b.rect(cx, y - card * 0.36, (card, card * 0.28), "#ff4d6d", u * 0.03)?;
            let month = b.text(line(1), (cx, y - card * 0.36), card * 0.17, card * 0.9, (WHITE, ""))?;
            let day = b.text(line(0), (cx, y + card * 0.13), card * 0.55, card * 0.9, ("#2d1e6b", ""))?;
            let t = b.title(title, (cx, cy + u * 0.12), u * 0.11, w * 0.86, (WHITE, ""))?;
            let s = b.text(line(2), (cx, cy + u * 0.27), u * 0.05, w * 0.86, ("#d9ccff", ""))?;
            [month, day, t].iter().for_each(|id| b.bold(*id));
            for id in [page, top, month, day] {
                b.enter(id, SlideDown, 0.0);
            }
            b.enter(t, SlideUp, 0.3);
            b.enter(s, Fade, 0.6);
        }
        "hiring" => {
            b.back("#0b7a75", "#19535f", 90.0)?;
            let (wide, tall) = (w * 0.86, u * 0.66);
            let card = b.rect(cx, cy, (wide, tall), "#f7f4ea", u * 0.04)?;
            let s = b.text(line(0), (cx, cy - u * 0.2), u * 0.065, wide * 0.86, ("#0b7a75", ""))?;
            let t = b.title(title, (cx, cy - u * 0.03), u * 0.12, wide * 0.88, ("#14161c", "Lalezar"))?;
            b.bold(s);
            b.enter(card, Zoom, 0.0);
            b.enter(s, Fade, 0.3);
            b.enter(t, SlideUp, 0.4);
            b.button(line(1), (cx, cy + u * 0.19), u * 0.05, ("#d7263d", WHITE), 0.7)?;
        }
        "tip" => {
            b.back("#ffd166", "#ffb347", 60.0)?;
            let card = b.rect(cx, cy, (w * 0.84, u * 0.62), WHITE, u * 0.05)?;
            b.change(card, |l| {
                l.style = Style {
                    shadow_y: u * 0.015,
                    shadow_blur: u * 0.04,
                    shadow_color: "#00000030".into(),
                    ..Style::default()
                }
            });
            let t = b.title(title, (cx, cy + u * 0.03), u * 0.085, w * 0.74, ("#222431", ""))?;
            b.bold(t);
            b.enter(card, Zoom, 0.0);
            b.enter(t, SlideUp, 0.3);
            b.button(line(0), (cx, cy - u * 0.31), u * 0.05, ("#ef476f", WHITE), 0.5)?;
        }
        "congrats" => {
            b.back("#3a0ca3", "#7209b7", 45.0)?;
            b.particles(ParticleKind::Confetti, WHITE, 0.5)?;
            let s = b.text(line(0), (cx, cy - u * 0.12), u * 0.2, w * 0.86, ("#ffd60a", "Lalezar"))?;
            let t = b.title(title, (cx, cy + u * 0.14), u * 0.1, w * 0.86, (WHITE, ""))?;
            b.bold(t);
            b.enter(s, Bounce, 0.0);
            b.enter(t, SlideUp, 0.4);
        }
        "greeting" => {
            b.back("#0b1437", "#1f2f6b", 90.0)?;
            b.particles(ParticleKind::Dust, "#ffe9a8", 0.45)?;
            // A crescent: one circle with a part of it covered by the mask of another.
            let y = cy - u * 0.24;
            let moon = b.circle(cx, y, u * 0.28, "#f2c75c")?;
            b.change(moon, |l| {
                l.mask = Some(Mask {
                    shape: MaskShape::Ellipse,
                    x: 0.68,
                    y: 0.4,
                    width: 0.84,
                    height: 0.84,
                    feather: 0.0,
                    radius: 0.0,
                    invert: true,
                });
                l.motion = Some(Motion { kind: MotionKind::Swing, amount: 0.15, speed: 0.2 });
            });
            let t = b.title(title, (cx, cy + u * 0.1), u * 0.17, w * 0.86, ("#f7dc9a", "Amiri"))?;
            let s = b.text(line(0), (cx, cy + u * 0.34), u * 0.065, w * 0.8, (WHITE, "Amiri"))?;
            b.enter(moon, Fade, 0.0);
            b.enter(t, Zoom, 0.3);
            b.enter(s, Fade, 0.7);
        }
        "slide_title" => {
            b.back("#f8f9fc", "#e6ebf7", 60.0)?;
            b.rect(cx + side * (w / 2.0 - u * 0.02), cy, (u * 0.04, h), "#2f5bea", 0.0)?;
            b.circle(cx - side * w * 0.5, h, u * 0.7, "#2f5bea18")?;
            let t = b.title(title, (cx, cy - u * 0.05), u * 0.13, w * 0.84, ("#17203d", ""))?;
            b.rect(cx, cy + u * 0.13, (u * 0.2, u * 0.012), "#ff7a45", u * 0.006)?;
            b.text(line(0), (cx, cy + u * 0.21), u * 0.055, w * 0.8, ("#5c6684", ""))?;
            b.bold(t);
        }
        "slide_points" => {
            b.back("#ffffff", "#f3f6fd", 90.0)?;
            b.rect(cx, u * 0.13, (w, u * 0.26), "#2f5bea", 0.0)?;
            let t = b.title(title, (cx, u * 0.13), u * 0.09, w * 0.88, (WHITE, ""))?;
            b.bold(t);
            let points: Vec<&str> =
                (0..usual.len().max(more.len()).min(6)).map(line).filter(|l| !l.is_empty()).collect();
            let (top, room) = (u * 0.32, h - u * 0.4);
            let step = (room / points.len().max(1) as f32).min(u * 0.26);
            let first = top + (room - step * points.len() as f32) / 2.0;
            for (i, point) in points.iter().enumerate() {
                let y = first + step * (i as f32 + 0.5);
                let tall = step * 0.78;
                let wide = w * 0.88;
                b.rect(cx, y, (wide, tall), "#e9eefb", u * 0.025)?;
                let x = cx + side * (wide / 2.0 - tall * 0.55);
                b.circle(x, y, tall * 0.62, "#ff7a45")?;
                let n = b.text(&(i + 1).to_string(), (x, y), tall * 0.36, tall, (WHITE, ""))?;
                b.text(
                    point,
                    (cx - side * tall * 0.45, y),
                    (tall * 0.38).min(u * 0.06),
                    wide - tall * 1.4,
                    ("#17203d", ""),
                )?;
                b.bold(n);
            }
        }
        "slide_compare" => {
            b.back("#ffffff", "#f3f6fd", 90.0)?;
            let t = b.title(title, (cx, u * 0.14), u * 0.09, w * 0.88, ("#17203d", ""))?;
            b.bold(t);
            let tall = h > w;
            let (top, room) = (u * 0.27, h - u * 0.33);
            for i in 0..2 {
                let way = if i == 0 { side } else { -side };
                let (x, y, size) = if tall {
                    (cx, top + room * (0.25 + 0.5 * i as f32), (w * 0.88, room * 0.46))
                } else {
                    (cx + way * w * 0.225, top + room / 2.0, (w * 0.42, room))
                };
                let (color, soft) = if i == 0 { ("#8d99ae", "#eef0f4") } else { ("#2f5bea", "#e3eafd") };
                b.rect(x, y, size, soft, u * 0.03)?;
                let head = u * 0.13;
                b.rect(x, y - size.1 / 2.0 + head * 0.75, (size.0 * 0.86, head), color, u * 0.02)?;
                let name =
                    b.text(line(i * 2), (x, y - size.1 / 2.0 + head * 0.75), head * 0.48, size.0 * 0.8, (WHITE, ""))?;
                b.text(line(i * 2 + 1), (x, y + head * 0.6), u * 0.055, size.0 * 0.86, ("#17203d", ""))?;
                b.bold(name);
            }
        }
        "slide_number" => {
            b.back("#2f5bea", "#1a2f8f", 60.0)?;
            b.text(line(0), (cx, cy - u * 0.1), u * 0.42, w * 0.9, (WHITE, "Lalezar"))?;
            b.title(title, (cx, cy + u * 0.23), u * 0.075, w * 0.86, ("#dbe4ff", ""))?;
        }
        "slide_end" => {
            b.back("#17203d", "#2f5bea", 60.0)?;
            let t = b.title(title, (cx, cy - u * 0.05), u * 0.17, w * 0.86, (WHITE, ""))?;
            b.text(line(0), (cx, cy + u * 0.2), u * 0.065, w * 0.8, ("#ffb38f", ""))?;
            b.bold(t);
        }
        _ => return Ok(false),
    }
    Ok(true)
}
