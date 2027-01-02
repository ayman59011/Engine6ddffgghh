use crate::command::add_layer;
use crate::*;

/// Name and purpose of each ready design.
pub const TEMPLATES: [(&str, &str); 22] = [
    ("quote", "a quotation in an elegant font"),
    ("countdown", "3, 2, 1 before the title"),
    ("end_screen", "closing card asking to subscribe"),
    ("intro", "animated title card for a video"),
    ("lower_third", "name bar that slides in at the bottom"),
    ("post", "square social media post"),
    ("hook", "large words on yellow that catch the eye at the start of a short video"),
    ("news", "news bar at the bottom; more: label"),
    ("chapter", "title of a part of a video; more: its number"),
    ("follow", "small card with a name and a follow button; more: button"),
    ("sale", "offer; more: percent, line under it, button"),
    ("product", "new product, with a place for its picture; more: badge, price, line under the title"),
    ("event", "invitation; more: day, month, time and place"),
    ("hiring", "job offer; more: line above, button"),
    ("tip", "advice on a card; more: label"),
    ("congrats", "congratulations with confetti; more: large word above the title"),
    ("greeting", "greeting for a feast, with a crescent; more: line under it"),
    ("slide_title", "first slide; more: speaker"),
    ("slide_points", "slide with up to 6 points; more: the points"),
    ("slide_compare", "slide with two cards; more: first name, its text, second name, its text"),
    ("slide_number", "slide with one large number; more: the number"),
    ("slide_end", "last slide; more: line under the title"),
];

pub(crate) fn build(p: &mut Project, name: &str, title: &str, at: Option<f32>, more: &[String]) -> Result<(), String> {
    if more.len() > 12 {
        return Err("a design has at most 12 more lines".into());
    }
    let mut next = p.clone();
    next.layers.clear();
    if let Some(at) = at {
        if !(0.0..=MAX_SECONDS).contains(&at) {
            return Err("insert the design at 0 or later".into());
        }
        // A card of its own, rather than one as long as the whole project.
        next.duration = 5.0;
    }
    if at.is_none() && name == "post" {
        (next.width, next.height) = (1080, 1080);
    }
    let (w, h, d) = (next.width as f32, next.height as f32, next.duration);
    let add = |p: &mut Project, content, x, y| {
        add_layer(
            p,
            LayerSpec { content, name: None, start: None, end: None, x: Some(x), y: Some(y), ..LayerSpec::default() },
        )
    };
    let words = |text: &str, size: f32, font: &str| Content::Text {
        text: text.to_string(),
        size,
        color: "#ffffff".into(),
        font: font.into(),
    };
    let text = |size: f32| words(title, size, "");
    let rect = |width, height, color: &str, radius| Content::Rect { width, height, color: color.into(), radius };
    let key = |p: &mut Project, id, prop, t, value, ease| {
        apply(p, Command::Keyframe { id, prop, t, value, ease }).map(|_| ())
    };
    match name {
        "intro" => {
            let bar = add(&mut next, rect(w * 0.5, h * 0.012, "#ff4d6d", 4.0), w / 2.0, h * 0.62)?;
            let t = add(&mut next, text(h * 0.11), w / 2.0, h * 0.5)?;
            let end = (d * 0.3).min(1.0);
            key(&mut next, bar, Prop::Scale, 0.0, 0.0, Ease::EaseOut)?;
            key(&mut next, bar, Prop::Scale, end, 1.0, Ease::Linear)?;
            key(&mut next, t, Prop::Y, 0.0, h * 0.58, Ease::Back)?;
            key(&mut next, t, Prop::Y, end, h * 0.5, Ease::Linear)?;
            key(&mut next, t, Prop::Opacity, 0.0, 0.0, Ease::Linear)?;
            key(&mut next, t, Prop::Opacity, end, 1.0, Ease::Linear)?;
        }
        "lower_third" => {
            let (bw, bh) = (w * 0.45, h * 0.13);
            let bar = add(&mut next, rect(bw, bh, "#1b1f3bdd", 14.0), bw / 2.0 + 40.0, h * 0.82)?;
            let t = add(&mut next, text(bh * 0.45), bw / 2.0 + 40.0, h * 0.82)?;
            for id in [bar, t] {
                key(&mut next, id, Prop::X, 0.0, -bw / 2.0, Ease::EaseOut)?;
                key(&mut next, id, Prop::X, (d * 0.3).min(0.7), bw / 2.0 + 40.0, Ease::Linear)?;
            }
        }
        "post" => {
            next.background = "#2b2d6e".into();
            add(
                &mut next,
                Content::Ellipse { width: w * 0.8, height: h * 0.8, color: "#ff4d6d".into() },
                w / 2.0,
                h / 2.0,
            )?;
            add(&mut next, rect(w * 0.7, h * 0.25, "#101018cc", 30.0), w / 2.0, h / 2.0)?;
            add(&mut next, text(h * 0.075), w / 2.0, h / 2.0)?;
        }
        "quote" => {
            next.background = "#14213d".into();
            add(&mut next, words("❝", h * 0.25, "Amiri"), w / 2.0, h * 0.24)?;
            let t = add(&mut next, words(title, h * 0.09, "Amiri"), w / 2.0, h * 0.55)?;
            let enter = Transition { kind: TransitionKind::Wipe, seconds: (d * 0.4).clamp(0.05, 1.2) };
            apply(&mut next, Command::SetTransitions { id: t, enter: Some(enter), exit: None })?;
        }
        "countdown" => {
            let step = (d / 5.0).clamp(0.2, 1.0);
            for (i, n) in ["3", "2", "1", title].iter().enumerate() {
                let size = if i == 3 { h * 0.12 } else { h * 0.4 };
                let id = add(&mut next, words(n, size, "Lalezar"), w / 2.0, h / 2.0)?;
                let start = step * i as f32;
                let end = if i == 3 { d.max(start + step) } else { start + step };
                let enter = Transition { kind: TransitionKind::Zoom, seconds: step * 0.4 };
                apply(&mut next, Command::SetTransitions { id, enter: Some(enter), exit: None })?;
                let l = next.layers.iter_mut().find(|l| l.id == id).ok_or("missing layer")?;
                (l.start, l.end) = (start, end);
            }
        }
        "end_screen" => {
            next.background = "#101018".into();
            let t = add(&mut next, text(h * 0.1), w / 2.0, h * 0.35)?;
            let button = add(&mut next, rect(w * 0.3, h * 0.14, "#e63946", h * 0.07), w / 2.0, h * 0.65)?;
            let label = add(&mut next, words("اشترك", h * 0.06, "Tajawal"), w / 2.0, h * 0.65)?;
            for (id, kind) in
                [(t, TransitionKind::SlideDown), (button, TransitionKind::SlideUp), (label, TransitionKind::SlideUp)]
            {
                let enter = Transition { kind, seconds: (d * 0.3).clamp(0.05, 0.8) };
                apply(&mut next, Command::SetTransitions { id, enter: Some(enter), exit: None })?;
            }
        }
        other if designs::build(&mut next, other, title, more)? => {}
        other => return Err(format!("unknown template '{other}'")),
    }
    if let Some(at) = at {
        let (width, height) = (next.width, next.height);
        let background = next.background.clone();
        let mut layers = std::mem::take(&mut next.layers);
        // The design's own background becomes a layer under it.
        if background != p.background {
            let color = background;
            let content = Content::Rect { width: width as f32, height: height as f32, color, radius: 0.0 };
            add(&mut next, content, w / 2.0, h / 2.0)?;
            layers.insert(0, next.layers.remove(0));
        }
        let mut whole = p.clone();
        whole.next_id = next.next_id;
        for mut l in layers {
            l.start += at;
            l.end += at;
            for prop in Prop::ALL {
                l.track_mut(prop).keys.iter_mut().for_each(|k| k.t += at);
            }
            l.morphs.iter_mut().for_each(|m| m.t += at);
            whole.layers.push(l);
        }
        whole.duration = whole.duration.max(at + d).min(MAX_SECONDS);
        next = whole;
    }
    *p = next;
    Ok(())
}
