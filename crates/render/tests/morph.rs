//! Shapes that turn into other shapes.
use studio_core::*;
use studio_render::Renderer;
use tiny_skia::Pixmap;

fn page(content: Content) -> (Project, u64) {
    let mut p = Project { width: 400, height: 300, duration: 4.0, background: "#000000".into(), ..Project::default() };
    let id =
        apply(&mut p, Command::AddLayer { layer: LayerSpec { content, ..LayerSpec::default() } }).unwrap().unwrap();
    (p, id)
}

fn all() -> Vec<(Form, Content)> {
    let (width, height, color) = (200.0, 160.0, "#ffffff".to_string());
    let mut all = vec![
        (Form::Rect { radius: 0.0 }, Content::Rect { width, height, color: color.clone(), radius: 0.0 }),
        (Form::Rect { radius: 30.0 }, Content::Rect { width, height, color: color.clone(), radius: 30.0 }),
        (Form::Ellipse, Content::Ellipse { width, height, color: color.clone() }),
    ];
    all.extend(
        ShapeKind::ALL.map(|kind| (Form::Shape { kind }, Content::Shape { kind, width, height, color: color.clone() })),
    );
    all
}

fn into(form: Form, t: f32) -> Morph {
    Morph { t, seconds: 1.0, into: form, width: 200.0, height: 160.0, color: String::new(), ease: Ease::Linear }
}

/// How bright it is, the middle of the light, and how many pieces it is in.
fn light(pix: &Pixmap) -> (f32, [f32; 2], usize) {
    let w = pix.width() as usize;
    let on: Vec<f32> = pix.pixels().iter().map(|p| p.red() as f32 / 255.0).collect();
    let sum: f32 = on.iter().sum();
    let mid = |f: &dyn Fn(usize) -> usize| on.iter().enumerate().map(|(i, v)| f(i) as f32 * v).sum::<f32>() / sum;
    let mut seen = vec![false; on.len()];
    let mut pieces = 0;
    for i in 0..on.len() {
        if on[i] < 0.5 || seen[i] {
            continue;
        }
        pieces += 1;
        let mut next = vec![i];
        seen[i] = true;
        while let Some(i) = next.pop() {
            for j in [i - 1, i + 1, i - w, i + w] {
                if on[j] >= 0.5 && !seen[j] {
                    seen[j] = true;
                    next.push(j);
                }
            }
        }
    }
    (sum, [mid(&|i| i % w), mid(&|i| i / w)], pieces)
}

fn apart(a: &Pixmap, b: &Pixmap) -> f32 {
    let far = |(a, b): (&u8, &u8)| a.abs_diff(*b) as f32 / 255.0;
    a.data().iter().zip(b.data()).map(far).sum::<f32>() / 3.0
}

#[test]
fn every_shape_begins_and_ends_as_itself_and_changes_evenly() {
    let mut r = Renderer::new(".");
    let look = std::env::var_os("LOOK").map(std::path::PathBuf::from);
    for (i, (_, from)) in all().into_iter().enumerate() {
        for (j, (form, to)) in all().into_iter().enumerate() {
            let (mut p, id) = page(from.clone());
            let still = r.frame(&p, 0.0, 1.0).unwrap();
            apply(&mut p, Command::SetMorphs { id, morphs: vec![into(form, 1.0)] }).unwrap();
            let mut frame = |t: f32| r.frame(&p, t, 1.0).unwrap();
            let name = format!("{i} to {j}");
            assert!(frame(0.5) == still && frame(1.0) == still, "{name}");
            let whole = light(&still).0;
            // The moment it begins and the moment before its end are as good as the shapes themselves.
            assert!(apart(&frame(1.002), &still) < whole * 0.03, "{name}: {}", apart(&frame(1.002), &still));
            let end = frame(2.0);
            assert!(frame(3.0) == end);
            assert!(apart(&frame(1.998), &end) < light(&end).0 * 0.03, "{name}: {}", apart(&frame(1.998), &end));
            let middle = frame(1.5);
            if let Some(d) = &look {
                middle.save_png(d.join(format!("morph {i} {j}.png"))).unwrap();
            }
            let (a, b, m) = (light(&still), light(&end), light(&middle));
            assert_eq!(m.2, 1, "{name}: fell apart");
            // It does not turn inside out on the way.
            let least = a.0.min(b.0) * 0.6;
            assert!(m.0 > least && m.0 < a.0.max(b.0) * 1.15, "{name}: {a:?} {b:?} {m:?}");
            drop(frame);
            assert!(end == r.frame(&page(to).0, 0.0, 1.0).unwrap(), "{name}");
        }
    }
}

#[test]
fn size_colour_order_and_time_of_changes() {
    let mut r = Renderer::new(".");
    let red = Content::Rect { width: 100.0, height: 100.0, color: "#ff0000".into(), radius: 0.0 };
    let (mut p, id) = page(red);
    let blue = Morph { width: 200.0, height: 100.0, color: "#0000ff".into(), ..into(Form::Rect { radius: 0.0 }, 1.0) };
    let drawn = Form::Drawn { points: vec![[0.0, 0.0], [1.0, 0.0], [0.5, 1.0]] };
    // Given out of order, and the last keeps the colour before it.
    apply(&mut p, Command::SetMorphs { id, morphs: vec![into(drawn, 2.5), blue.clone()] }).unwrap();
    let half = r.frame(&p, 1.5, 1.0).unwrap();
    let at = |pix: &Pixmap, x: u32, y: u32| pix.pixel(x, y).map(|c| (c.red(), c.green(), c.blue())).unwrap();
    assert_eq!(at(&half, 200, 150), (128, 0, 128));
    assert_eq!((at(&half, 126, 150), at(&half, 124, 150)), ((128, 0, 128), (0, 0, 0)));
    assert_eq!(at(&r.frame(&p, 3.9, 1.0).unwrap(), 200, 110), (0, 0, 255));
    // It goes along when the clip is moved in time, and survives being saved.
    let end = p.layers[0].end + 1.0;
    apply(&mut p, Command::Arrange { places: vec![Place { id, start: 1.0, end }] }).unwrap();
    assert!(r.frame(&p, 2.5, 1.0).unwrap() == half);
    let again: Project = serde_json::from_str(&serde_json::to_string(&p).unwrap()).unwrap();
    assert!(again == p);
    // An ease that goes too far is not cut off.
    let far = Morph { ease: Ease::Back, ..blue.clone() };
    apply(&mut p, Command::SetMorphs { id, morphs: vec![far] }).unwrap();
    assert!(at(&r.frame(&p, 1.6, 1.0).unwrap(), 303, 150).2 > 200);
    for bad in [
        Morph { width: 0.0, ..blue.clone() },
        Morph { t: f32::NAN, ..blue.clone() },
        Morph { color: "blue".into(), ..blue.clone() },
        into(Form::Drawn { points: vec![[0.0, 0.0]] }, 1.0),
    ] {
        assert!(apply(&mut p, Command::SetMorphs { id, morphs: vec![bad] }).is_err());
    }
}
