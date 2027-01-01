use studio_core::*;
use studio_render::{export, Renderer};

fn add(p: &mut Project, content: Content) -> u64 {
    let layer = LayerSpec { content, name: None, start: None, end: None, x: None, y: None };
    apply(p, Command::AddLayer { layer }).unwrap().unwrap()
}

fn small() -> Project {
    Project { width: 100, height: 60, fps: 10, duration: 1.0, background: "#000000".into(), ..Project::default() }
}

fn dir(name: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("studio-r-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn rgb(p: &tiny_skia::Pixmap, x: u32, y: u32) -> [u8; 3] {
    let c = p.pixel(x, y).unwrap();
    [c.red(), c.green(), c.blue()]
}

#[test]
fn shapes_effects_and_arabic_text_reach_the_canvas() {
    let mut p = small();
    let id = add(&mut p, Content::Rect { width: 20.0, height: 20.0, color: "#ff0000".into(), radius: 0.0 });
    let mut r = Renderer::new(".");
    let f = r.frame(&p, 0.0, 1.0).unwrap();
    assert_eq!((rgb(&f, 50, 30), rgb(&f, 5, 5)), ([255, 0, 0], [0, 0, 0]));
    apply(&mut p, Command::SetEffects { id, effects: vec![Effect::Invert] }).unwrap();
    assert_eq!(rgb(&r.frame(&p, 0.0, 1.0).unwrap(), 50, 30), [0, 255, 255]);
    apply(&mut p, Command::SetEffects { id, effects: vec![Effect::Blur { radius: 10.0 }] }).unwrap();
    let edge = rgb(&r.frame(&p, 0.0, 1.0).unwrap(), 62, 30)[0];
    assert!(edge > 0 && edge < 255, "{edge}");

    let mut p = small();
    add(&mut p, Content::Text { text: "مرحبا".into(), size: 30.0, color: "#ffffff".into(), font: String::new() });
    let f = r.frame(&p, 0.0, 1.0).unwrap();
    assert!(f.pixels().iter().filter(|c| c.red() > 128).count() > 50);
}

#[test]
fn mp4_with_video_and_sound_round_trips() {
    let d = dir("mp4");
    // A one second red clip with a tone, made by ffmpeg.
    let ok = std::process::Command::new("ffmpeg")
        .args(["-v", "error", "-y", "-f", "lavfi", "-i", "color=red:s=64x48:r=10:d=1", "-f", "lavfi", "-i", "sine=d=1"])
        .args(["-c:v", "libx264", "-pix_fmt", "yuv420p", "-shortest"])
        .arg(d.join("in.mp4"))
        .status()
        .unwrap();
    assert!(ok.success());
    let mut p = small();
    add(&mut p, Content::Video { path: "in.mp4".into(), offset: 0.0, volume: 1.0 });
    let mut r = Renderer::new(&d);
    for t in [0.0, 0.5, 0.2, 5.0] {
        if t < 1.0 {
            assert!(rgb(&r.frame(&p, t, 1.0).unwrap(), 50, 30)[0] > 200, "frame at {t}");
        }
    }
    export(&p, &d, &d.join("out.mp4"), 0.0, &mut |_| true).unwrap();
    let streams = std::process::Command::new("ffprobe")
        .args(["-v", "error", "-show_entries", "stream=codec_name", "-of", "csv=p=0"])
        .arg(d.join("out.mp4"))
        .output()
        .unwrap();
    let streams = String::from_utf8_lossy(&streams.stdout);
    assert!(streams.contains("h264") && streams.contains("aac"), "{streams}");
}

#[test]
fn gif_png_and_cancel() {
    let d = dir("gif");
    let mut p = small();
    add(&mut p, Content::Ellipse { width: 30.0, height: 30.0, color: "#00ff00".into() });
    for name in ["a.gif", "a.png"] {
        export(&p, &d, &d.join(name), 0.0, &mut |_| true).unwrap();
        assert!(d.join(name).metadata().unwrap().len() > 0);
    }
    assert!(export(&p, &d, &d.join("b.mp4"), 0.0, &mut |_| false).is_err());
    assert!(!d.join("b.mp4").exists() && !d.join("b.part.mp4").exists());
}

#[test]
fn crop_and_fade_change_the_picture() {
    let mut p = small();
    let id = add(&mut p, Content::Rect { width: 40.0, height: 40.0, color: "#ff0000".into(), radius: 0.0 });
    let crop = Crop { left: 0.25, right: 0.25, ..Crop::default() };
    apply(&mut p, Command::SetClip { id, speed: None, crop: Some(crop), fade_in: Some(0.5), fade_out: None }).unwrap();
    let mut r = Renderer::new(".");
    let f = r.frame(&p, 0.9, 1.0).unwrap();
    assert_eq!((rgb(&f, 50, 30), rgb(&f, 35, 30)), ([255, 0, 0], [0, 0, 0]));
    let half = rgb(&r.frame(&p, 0.25, 1.0).unwrap(), 50, 30)[0];
    assert!((100..160).contains(&half), "{half}");
}

#[test]
fn mix_follows_speed_fade_and_start_point() {
    let d = dir("mix");
    let ok = std::process::Command::new("ffmpeg")
        .args(["-v", "error", "-y", "-f", "lavfi", "-i", "sine=d=2"])
        .arg(d.join("a.wav"))
        .status()
        .unwrap();
    assert!(ok.success());
    let mut p = Project { duration: 4.0, ..small() };
    let id = add(&mut p, Content::Audio { path: "a.wav".into(), offset: 0.0, volume: 1.0 });
    let two =
        Command::UpdateLayer { id, name: None, content: None, start: None, end: Some(2.0), visible: None, blend: None };
    apply(&mut p, two).unwrap();
    // Half speed doubles the two seconds to four.
    let clip = Command::SetClip { id, speed: Some(0.5), crop: None, fade_in: None, fade_out: Some(1.0) };
    apply(&mut p, clip).unwrap();
    // Played from 1 s: 3 s of stereo 16-bit sound at 8 kHz.
    let out = studio_render::audio::playback(&p, &d, 1.0, 8000).unwrap().unwrap().output().unwrap();
    let samples: Vec<i32> = out.stdout.chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]]) as i32).collect();
    assert!((samples.len() as i32 - 48000).abs() < 2000, "{}", samples.len());
    let loud = |second: f32| {
        let i = (second * 16000.0) as usize;
        samples[i..i + 1600].iter().map(|s| s.abs()).max().unwrap()
    };
    assert!(loud(0.5) > 1000 && loud(2.85) < loud(0.5) / 2, "{} {}", loud(0.5), loud(2.85));
    let peaks = studio_render::audio::waveform(&d.join("a.wav")).unwrap();
    assert!((99..=101).contains(&peaks.len()) && peaks[50] > 0.05, "{}", peaks.len());
    export(&p, &d, &d.join("o.mp4"), 0.0, &mut |_| true).unwrap();
}

#[test]
fn masks_outlines_shadows_and_transitions_draw() {
    let mut p = small();
    let id = add(&mut p, Content::Rect { width: 20.0, height: 20.0, color: "#ff0000".into(), radius: 0.0 });
    let mut r = Renderer::new(".");
    let style = Style {
        outline: 4.0,
        outline_color: "#00ff00".into(),
        shadow_x: 12.0,
        shadow_color: "#0000ff".into(),
        ..Style::default()
    };
    apply(&mut p, Command::SetStyle { id, style }).unwrap();
    let f = r.frame(&p, 0.5, 1.0).unwrap();
    // The layer, its outline, then the shadow reaching further right; the centre has not moved.
    assert_eq!((rgb(&f, 50, 30), rgb(&f, 38, 30), rgb(&f, 70, 30)), ([255, 0, 0], [0, 255, 0], [0, 0, 255]));

    apply(&mut p, Command::SetStyle { id, style: Style::default() }).unwrap();
    let mask = Mask { shape: MaskShape::Ellipse, width: 1.0, height: 1.0, ..Mask::default() };
    apply(&mut p, Command::SetMask { id, mask: Some(mask) }).unwrap();
    let f = r.frame(&p, 0.5, 1.0).unwrap();
    assert_eq!((rgb(&f, 50, 30), rgb(&f, 41, 21)), ([255, 0, 0], [0, 0, 0]));

    apply(&mut p, Command::SetMask { id, mask: None }).unwrap();
    for kind in TransitionKind::ALL {
        let t = Some(Transition { kind, seconds: 0.4 });
        apply(&mut p, Command::SetTransitions { id, enter: t, exit: t }).unwrap();
        // Absent at the very start, whole in the middle, and on its way out near the end.
        assert_eq!(rgb(&r.frame(&p, 0.0, 1.0).unwrap(), 50, 30), [0, 0, 0], "{kind:?}");
        assert_eq!(rgb(&r.frame(&p, 0.5, 1.0).unwrap(), 50, 30), [255, 0, 0], "{kind:?}");
        assert_ne!(r.frame(&p, 0.9, 1.0).unwrap().data(), r.frame(&p, 0.5, 1.0).unwrap().data(), "{kind:?}");
    }
}

#[test]
fn every_font_and_effect_changes_the_picture() {
    let mut r = Renderer::new(".");
    let mut seen = Vec::new();
    for font in FONTS {
        let mut p = small();
        let text = "مرحبا Abc".into();
        add(&mut p, Content::Text { text, size: 20.0, color: "#ffffff".into(), font: font.into() });
        let picture = r.frame(&p, 0.0, 1.0).unwrap().data().to_vec();
        assert!(!seen.contains(&picture), "{font} fell back to another font");
        seen.push(picture);
    }
    let mut p = small();
    let id = add(&mut p, Content::Ellipse { width: 50.0, height: 50.0, color: "#3080d0".into() });
    let plain = r.frame(&p, 0.0, 1.0).unwrap().data().to_vec();
    for effect in [
        Effect::Sepia { amount: 1.0 },
        Effect::Hue { degrees: 90.0 },
        Effect::Temperature { amount: 1.0 },
        Effect::Vignette { amount: 1.0 },
        Effect::Pixelate { size: 10.0 },
    ] {
        apply(&mut p, Command::SetEffects { id, effects: vec![effect.clone()] }).unwrap();
        assert_ne!(r.frame(&p, 0.0, 1.0).unwrap().data(), plain, "{effect:?}");
    }
}
