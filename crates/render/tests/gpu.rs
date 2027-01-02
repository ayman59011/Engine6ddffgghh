//! The graphics card gives the same pictures as the processor. On a computer without a card, one that the
//! processor imitates is enough; without even that there is nothing to compare.
use studio_core::*;
use studio_render::{gpu, Renderer};

/// A picture with edges, soft colours and see-through parts.
fn picture(file: &std::path::Path) {
    image::RgbaImage::from_fn(900, 600, |x, y| {
        let square = (x / 60 + y / 60) % 2 * 90;
        let a = if (x as i32 - 450).pow(2) + (y as i32 - 300).pow(2) < 220 * 220 { 255 } else { (x * 255 / 900) as u8 };
        image::Rgba([(x * 255 / 900) as u8, (y * 165 / 600 + square) as u8, ((x * 7) ^ (y * 3)) as u8, a])
    })
    .save(file)
    .unwrap();
}

#[test]
fn the_card_draws_what_the_processor_draws() {
    std::env::set_var("MOTION_STUDIO_ANY_CARD", "1");
    let Some(name) = gpu::name() else {
        println!("no card to test");
        return;
    };
    println!("{name}");
    let dir = std::env::temp_dir().join(format!("studio-gpu-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    picture(&dir.join("a.png"));
    let cube: String =
        (0..27).map(|i| format!("{} {} {}\n", (i / 9) as f32 / 2.0, (i / 3 % 3) as f32 / 2.5, 0.3)).collect();
    std::fs::write(dir.join("a.cube"), format!("LUT_3D_SIZE 3\n{cube}")).unwrap();

    let (wide, color) = (0.4, "#3060c0".to_string());
    let effects: Vec<(&str, Vec<Effect>)> = vec![
        ("blur", vec![Effect::Blur { radius: 23.0 }]),
        ("glow", vec![Effect::Glow { radius: 30.0, amount: 1.2 }]),
        (
            "colours",
            vec![
                Effect::Brightness { amount: 0.1 },
                Effect::Contrast { amount: wide },
                Effect::Saturation { amount: -0.5 },
                Effect::Hue { degrees: 70.0 },
            ],
        ),
        (
            "looks",
            vec![Effect::Sepia { amount: 0.6 }, Effect::Temperature { amount: 0.5 }, Effect::Vignette { amount: 0.8 }],
        ),
        ("tint", vec![Effect::Invert, Effect::Tint { color: color.clone(), amount: wide }]),
        ("key", vec![Effect::ChromaKey { color, tolerance: 0.3 }, Effect::Invert]),
        (
            "light",
            vec![Effect::Levels { shadows: 0.5, midtones: -0.3, highlights: 0.4 }, Effect::Sharpen { amount: 0.7 }],
        ),
        ("shapes", vec![Effect::RgbSplit { amount: 12.0 }, Effect::Pixelate { size: 9.0 }]),
        (
            "tables",
            vec![
                Effect::Curves {
                    all: vec![[0.0, 0.1], [0.5, 0.7], [1.0, 1.0]],
                    red: vec![[0.0, 0.0], [1.0, 0.8]],
                    green: vec![],
                    blue: vec![],
                },
                Effect::Lut { path: "a.cube".into(), amount: 0.7 },
            ],
        ),
        (
            "with grain",
            vec![Effect::Blur { radius: 8.0 }, Effect::Grain { amount: 0.5 }, Effect::Invert, Effect::Invert],
        ),
    ];
    let mut cases: Vec<(String, Project)> = Vec::new();
    let empty =
        || Project { width: 1600, height: 1200, duration: 2.0, background: "#204030".into(), ..Project::default() };
    let add = |p: &mut Project, scale: f32, x: f32| -> u64 {
        let content = Content::Image { path: "a.png".into() };
        let (scale, x) = (Some(scale), Some(x));
        let layer = LayerSpec { content, scale, x, start: Some(0.0), end: Some(2.0), ..LayerSpec::default() };
        apply(p, Command::AddLayer { layer }).unwrap().unwrap()
    };
    for (name, effects) in effects {
        let mut p = empty();
        let id = add(&mut p, 1.0, 800.0);
        apply(&mut p, Command::SetEffects { id, effects }).unwrap();
        cases.push((name.into(), p));
    }
    for (name, blend) in [
        ("normal", Blend::Normal),
        ("multiply", Blend::Multiply),
        ("screen", Blend::Screen),
        ("overlay", Blend::Overlay),
        ("add", Blend::Add),
        ("darken", Blend::Darken),
        ("lighten", Blend::Lighten),
        ("color dodge", Blend::ColorDodge),
        ("color burn", Blend::ColorBurn),
        ("hard light", Blend::HardLight),
        ("soft light", Blend::SoftLight),
        ("difference", Blend::Difference),
        ("exclusion", Blend::Exclusion),
        ("hue", Blend::Hue),
        ("saturation", Blend::Saturation),
        ("color", Blend::Color),
        ("luminosity", Blend::Luminosity),
    ] {
        let mut p = empty();
        for i in 0..8 {
            let id = add(&mut p, 0.5 + 0.2 * i as f32, 200.0 + 170.0 * i as f32);
            for (prop, value) in [(Prop::Rotation, 13.0 * i as f32), (Prop::Opacity, 1.0 - 0.1 * i as f32)] {
                apply(&mut p, Command::Set { id, prop, value }).unwrap();
            }
            p.layers.last_mut().unwrap().blend = blend;
        }
        cases.push((name.into(), p));
    }
    let mut p = empty();
    for (i, (x, y)) in [(40.0, 10.0), (-65.0, 30.0), (80.0, -20.0), (0.0, 50.0)].into_iter().enumerate() {
        let id = add(&mut p, 0.9, 300.0 + 300.0 * i as f32);
        apply(&mut p, Command::Set { id, prop: Prop::TiltY, value: x }).unwrap();
        apply(&mut p, Command::Set { id, prop: Prop::TiltX, value: y }).unwrap();
    }
    cases.push(("slanted".into(), p));

    let mut wrong = Vec::new();
    for (name, p) in &cases {
        let draw = |card: bool| {
            gpu::want(card);
            let mut r = Renderer::new(&dir);
            // The second frame uses what the first has sent.
            r.frame(p, 0.1, 1.0).unwrap();
            r.frame(p, 0.2, 1.0).unwrap()
        };
        let before = gpu::given();
        let own = draw(false);
        assert_eq!(gpu::given(), before);
        let card = draw(true);
        assert_eq!(gpu::trouble(), None, "{name}");
        assert!(gpu::given() > before, "{name}: the card was not used");
        assert_eq!((own.width(), own.height()), (card.width(), card.height()));
        let apart = |a: &u8, b: &u8| a.abs_diff(*b) as f64;
        let sum: f64 = own.data().iter().zip(card.data()).map(|(a, b)| apart(a, b)).sum();
        let many = own.data().iter().zip(card.data()).filter(|(a, b)| apart(a, b) > 3.0).count();
        let (mean, share) = (sum / own.data().len() as f64, many as f64 / own.data().len() as f64);
        println!("{name}: {mean:.4} apart, {:.4}% far", share * 100.0);
        if let Some(out) = std::env::var_os("KEEP_PICTURES") {
            own.save_png(std::path::Path::new(&out).join(format!("{name}-own.png"))).unwrap();
            card.save_png(std::path::Path::new(&out).join(format!("{name}-card.png"))).unwrap();
        }
        // Only the very edge of a turned picture may fall one pixel to the other side.
        if mean >= 0.15 || share >= 0.002 {
            wrong.push(name.clone());
        }
    }
    // A card that stops in the middle of the work: the processor goes on.
    let p = &cases[1].1;
    let mut r = Renderer::new(&dir);
    gpu::want(true);
    r.frame(p, 0.1, 1.0).unwrap();
    gpu::lose();
    // Without what it remembers of the frame before.
    r = Renderer::new(&dir);
    let after = r.frame(p, 0.2, 1.0).unwrap();
    assert!(gpu::trouble().is_some());
    gpu::want(false);
    assert!(after.data() == Renderer::new(&dir).frame(p, 0.2, 1.0).unwrap().data());
    assert!(wrong.is_empty(), "{wrong:?}");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_large_video_read_by_the_card_is_the_same_or_read_by_the_processor() {
    use studio_render::media;
    if !media::available() {
        return;
    }
    let dir = std::env::temp_dir().join(format!("studio-gpu-video-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let source = ["-v", "error", "-f", "lavfi", "-i", "testsrc2=s=2560x1440:r=30:d=1", "-pix_fmt", "yuv420p", "-y"];
    assert!(media::tool("ffmpeg").args(source).arg(dir.join("a.mp4")).status().unwrap().success());
    let mut p = Project { width: 1280, height: 720, duration: 1.0, ..Project::default() };
    let content = Content::Video { path: "a.mp4".into(), offset: 0.0, volume: 1.0 };
    let layer = LayerSpec { content, start: Some(0.0), end: Some(1.0), ..LayerSpec::default() };
    apply(&mut p, Command::AddLayer { layer }).unwrap();
    let draw = |card: bool| {
        media::read_on_card(card);
        let mut r = Renderer::new(&dir);
        [0.0, 0.5, 0.9].map(|t| r.frame(&p, t, 1.0).unwrap().data().to_vec())
    };
    let (own, card) = (draw(false), draw(true));
    media::read_on_card(false);
    for (a, b) in own.iter().zip(&card) {
        let sum: f64 = a.iter().zip(b).map(|(a, b)| a.abs_diff(*b) as f64).sum();
        assert!(sum / (a.len() as f64) < 2.0);
    }
    let _ = std::fs::remove_dir_all(dir);
}
