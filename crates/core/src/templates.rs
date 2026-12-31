use crate::command::add_layer;
use crate::*;

/// Name and purpose of each ready design.
pub const TEMPLATES: [(&str, &str); 3] = [
    ("intro", "animated title card for a video"),
    ("lower_third", "name bar that slides in at the bottom"),
    ("post", "square social media post"),
];

pub(crate) fn build(p: &mut Project, name: &str, title: &str) -> Result<(), String> {
    let mut next = p.clone();
    next.layers.clear();
    if name == "post" {
        (next.width, next.height) = (1080, 1080);
    }
    let (w, h, d) = (next.width as f32, next.height as f32, next.duration);
    let add = |p: &mut Project, content, x, y| {
        add_layer(p, LayerSpec { content, name: None, start: None, end: None, x: Some(x), y: Some(y) })
    };
    let text = |size: f32| Content::Text { text: title.to_string(), size, color: "#ffffff".into() };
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
        other => return Err(format!("unknown template '{other}'")),
    }
    *p = next;
    Ok(())
}
