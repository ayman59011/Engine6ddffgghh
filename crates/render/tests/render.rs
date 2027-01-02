use studio_core::*;
use studio_render::{export, Options, Renderer};

fn add(p: &mut Project, content: Content) -> u64 {
    let layer = LayerSpec { content, ..LayerSpec::default() };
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
    export(&p, &d, &d.join("out.mp4"), Options::default(), &mut |_| true).unwrap();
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
        export(&p, &d, &d.join(name), Options::default(), &mut |_| true).unwrap();
        assert!(d.join(name).metadata().unwrap().len() > 0);
    }
    assert!(export(&p, &d, &d.join("b.mp4"), Options::default(), &mut |_| false).is_err());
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
    export(&p, &d, &d.join("o.mp4"), Options::default(), &mut |_| true).unwrap();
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
        assert_ne!(r.frame(&p, 0.1, 1.0).unwrap().data(), r.frame(&p, 0.5, 1.0).unwrap().data(), "{kind:?}");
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
        Effect::Sharpen { amount: 1.0 },
        Effect::Glow { radius: 10.0, amount: 1.0 },
        Effect::Grain { amount: 1.0 },
        Effect::RgbSplit { amount: 4.0 },
        Effect::Levels { shadows: 0.0, midtones: 0.5, highlights: 0.0 },
    ] {
        apply(&mut p, Command::SetEffects { id, effects: vec![effect.clone()] }).unwrap();
        assert_ne!(r.frame(&p, 0.0, 1.0).unwrap().data(), plain, "{effect:?}");
    }
}

#[test]
fn curves_change_only_their_own_colour() {
    let mut r = Renderer::new(".");
    let mut p = small();
    let id = add(&mut p, Content::Ellipse { width: 50.0, height: 50.0, color: "#4080c0a0".into() });
    let plain = r.frame(&p, 0.0, 1.0).unwrap();
    let mut with = |all: Curve, red: Curve| {
        let effects = vec![Effect::Curves { all, red, green: vec![], blue: vec![] }];
        apply(&mut p, Command::SetEffects { id, effects }).map(|_| r.frame(&p, 0.0, 1.0).unwrap())
    };
    let straight = vec![[0.0, 0.0], [0.5, 0.5], [1.0, 1.0]];
    assert_eq!(with(straight.clone(), straight).unwrap().data(), plain.data());
    let f = with(vec![], vec![[0.0, 0.5], [1.0, 1.0]]).unwrap();
    let (new, old) = (rgb(&f, 50, 30), rgb(&plain, 50, 30));
    assert!(new[0] > old[0] + 40 && new[1..] == old[1..], "{new:?} {old:?}");
    // Upside down for all of them.
    let f = with(vec![[0.0, 1.0], [1.0, 0.0]], vec![]).unwrap();
    assert!(rgb(&f, 50, 30)[0] > old[0] && rgb(&f, 50, 30)[2] < old[2]);
    assert!(with(vec![[0.0, 0.0]], vec![]).is_err());
}

#[test]
fn shapes_gradients_flips_motion_and_drawings() {
    let mut r = Renderer::new(".");
    for kind in ShapeKind::ALL {
        let mut p = small();
        let id = add(&mut p, Content::Shape { kind, width: 40.0, height: 30.0, color: "#ff0000".into() });
        assert_eq!(rgb(&r.frame(&p, 0.0, 1.0).unwrap(), 50, 31), [255, 0, 0], "{kind:?}");
        for motion in MotionKind::ALL {
            let motion = Some(Motion { kind: motion, amount: 1.0, speed: 0.6 });
            apply(&mut p, Command::SetMotion { id, motion }).unwrap();
            let (a, b) = (r.frame(&p, 0.0, 1.0).unwrap(), r.frame(&p, 0.3, 1.0).unwrap());
            assert_ne!(a.data(), b.data(), "{motion:?}");
        }
    }
    let mut p = small();
    let id = add(&mut p, Content::Rect { width: 40.0, height: 20.0, color: "#ffffff".into(), radius: 0.0 });
    let gradient = Some(Gradient { from: "#ff0000".into(), to: "#0000ff".into(), angle: 0.0 });
    apply(&mut p, Command::SetGradient { id, gradient }).unwrap();
    let f = r.frame(&p, 0.0, 1.0).unwrap();
    assert!(rgb(&f, 32, 30)[0] > 200 && rgb(&f, 68, 30)[2] > 200);
    apply(&mut p, Command::SetFlags { id, flags: Flags { flip_x: Some(true), ..Flags::default() } }).unwrap();
    assert!(rgb(&r.frame(&p, 0.0, 1.0).unwrap(), 32, 30)[2] > 200);

    let mut p = small();
    let strokes = vec![Stroke { color: "#00ff00".into(), width: 6.0, points: vec![[10.0, 10.0], [90.0, 10.0]] }];
    add(&mut p, Content::Drawing { width: 100.0, height: 60.0, strokes });
    assert_eq!(rgb(&r.frame(&p, 0.0, 1.0).unwrap(), 50, 10), [0, 255, 0]);
}

#[test]
fn text_styles_and_reveal() {
    let mut r = Renderer::new(".");
    let ink = |f: &tiny_skia::Pixmap| f.pixels().iter().filter(|c| c.red() > 128).count();
    for font in FONTS {
        let mut p = small();
        let text = "مرحبا بك".into();
        let id = add(&mut p, Content::Text { text, size: 20.0, color: "#ffffff".into(), font: font.into() });
        let plain = ink(&r.frame(&p, 0.9, 1.0).unwrap());
        let text_style = TextStyle { bold: true, reveal: Reveal::Letters, reveal_seconds: 0.8, ..TextStyle::default() };
        apply(&mut p, Command::SetTextStyle { id, text_style }).unwrap();
        let steps = [0.0, 0.4, 0.9].map(|t| ink(&r.frame(&p, t, 1.0).unwrap()));
        assert!(steps[0] == 0 && steps[1] > 0 && steps[1] < steps[2] && steps[2] > plain, "{font} {plain} {steps:?}");
    }
}

#[test]
fn reverse_freeze_keyed_volume_and_small_previews() {
    let d = dir("rev");
    // Black, then white after one second, with a tone.
    let ok = std::process::Command::new("ffmpeg")
        .args(["-v", "error", "-y", "-f", "lavfi", "-i", "color=black:s=64x48:r=10:d=1"])
        .args(["-f", "lavfi", "-i", "color=white:s=64x48:r=10:d=1", "-f", "lavfi", "-i", "sine=d=2"])
        .args(["-filter_complex", "[0:v][1:v]concat=n=2[v]", "-map", "[v]", "-map", "2:a", "-pix_fmt", "yuv420p"])
        .arg(d.join("bw.mp4"))
        .status()
        .unwrap();
    assert!(ok.success());
    let mut p = Project { duration: 2.0, ..small() };
    let id = add(&mut p, Content::Video { path: "bw.mp4".into(), offset: 0.0, volume: 1.0 });
    let mut r = Renderer::new(&d);
    let mut light = |p: &Project, t: f32, zoom: f32| {
        let f = r.frame(p, t, zoom).unwrap();
        rgb(&f, f.width() / 2, f.height() / 2)[0] > 128
    };
    for zoom in [1.0, 0.3] {
        assert_eq!((light(&p, 0.5, zoom), light(&p, 1.5, zoom)), (false, true));
    }
    apply(&mut p, Command::SetFlags { id, flags: Flags { reverse: Some(true), ..Flags::default() } }).unwrap();
    assert_eq!((light(&p, 0.5, 1.0), light(&p, 1.5, 1.0)), (true, false));
    apply(&mut p, Command::SetFlags { id, flags: Flags { reverse: Some(false), ..Flags::default() } }).unwrap();

    for (t, value) in [(0.0, 0.0), (2.0, 1.0)] {
        apply(&mut p, Command::Keyframe { id, prop: Prop::Volume, t, value, ease: Ease::Linear }).unwrap();
    }
    export(&p, &d, &d.join("o.wav"), Options::default(), &mut |_| true).unwrap();
    let peaks = studio_render::audio::waveform(&d.join("o.wav")).unwrap();
    assert!(peaks[10] < peaks[50] && peaks[50] < peaks[95], "{peaks:?}");

    apply(&mut p, Command::Freeze { id, t: 1.5, seconds: 1.0 }).unwrap();
    assert!(light(&p, 1.9, 1.0));
    let small = Options { scale: 0.5, fps: 5, quality: 0.2, ..Options::default() };
    export(&p, &d, &d.join("s.mp4"), small, &mut |_| true).unwrap();
    let info = studio_render::media::probe(&d.join("s.mp4")).unwrap();
    assert_eq!((info.width, info.height, info.has_audio), (50, 30, true));
    assert!((info.duration - 2.0).abs() < 0.3);
    assert_eq!(studio_render::media::thumbnail(&d.join("bw.mp4"), 1.5, 24).unwrap().height(), 24);
}

#[test]
fn silences_are_found() {
    let mut peaks = vec![0.0; 200];
    peaks[50..80].fill(0.5);
    peaks[85..100].fill(0.5);
    peaks[160..180].fill(0.5);
    let found = studio_render::audio::sounding(&peaks, 0.05, 0.3);
    assert_eq!(found.len(), 2, "{found:?}");
    assert!((found[0][0] - 0.92).abs() < 0.01 && (found[1][1] - 3.66).abs() < 0.01, "{found:?}");
}

#[test]
fn a_colour_file_changes_a_layer_and_a_damaged_one_is_reported() {
    let d = dir("lut");
    // Red and blue trade places.
    let corners = (0..8).map(|i| format!("{} {} {}\n", i >> 2 & 1, i >> 1 & 1, i & 1)).collect::<String>();
    std::fs::write(d.join("swap.cube"), format!("LUT_3D_SIZE 2\n{corners}")).unwrap();
    std::fs::write(d.join("bad.cube"), "LUT_3D_SIZE 2\n0 0 0\n").unwrap();
    let mut p = small();
    let id = add(&mut p, Content::Rect { width: 20.0, height: 20.0, color: "#ff8000".into(), radius: 0.0 });
    let mut r = Renderer::new(&d);
    let lut = |path: &str, amount| Command::SetEffects { id, effects: vec![Effect::Lut { path: path.into(), amount }] };
    apply(&mut p, lut("swap.cube", 1.0)).unwrap();
    assert_eq!(rgb(&r.frame(&p, 0.0, 1.0).unwrap(), 50, 30), [0, 128, 255]);
    apply(&mut p, lut("swap.cube", 0.0)).unwrap();
    assert_eq!(rgb(&r.frame(&p, 0.0, 1.0).unwrap(), 50, 30), [255, 128, 0]);
    apply(&mut p, lut("bad.cube", 1.0)).unwrap();
    assert!(r.frame(&p, 0.0, 1.0).unwrap_err().contains("damaged"));
    drop(r);
    let _ = std::fs::remove_dir_all(d);
}

/// A red square 40 wide on a black canvas 100 by 60, from (30, 10) to (70, 50).
fn square() -> (Project, u64) {
    let mut p = small();
    let id = add(&mut p, Content::Rect { width: 40.0, height: 40.0, color: "#ff0000".into(), radius: 0.0 });
    (p, id)
}

#[test]
fn a_free_mask_shows_its_inside_and_moves() {
    let (mut p, id) = square();
    let mut r = Renderer::new(".");
    let red = |f: &tiny_skia::Pixmap, x, y| rgb(f, x, y)[0];
    let part = |x: f32, w: f32| vec![[x, 0.0], [x + w, 0.0], [x + w, 1.0], [x, 1.0]];
    let mut o = Outline { points: part(0.0, 0.5), ..Outline::default() };
    let mut show = |p: &mut Project, o: &Outline, t: f32| {
        apply(p, Command::SetOutline { id, outline: Some(o.clone()) }).unwrap();
        r.frame(p, t, 1.0).unwrap()
    };
    let f = show(&mut p, &o, 0.5);
    assert_eq!((red(&f, 31, 30), red(&f, 48, 30), red(&f, 52, 30)), (255, 255, 0));
    o.invert = true;
    let f = show(&mut p, &o, 0.5);
    assert_eq!((red(&f, 48, 30), red(&f, 52, 30)), (0, 255));
    (o.invert, o.feather) = (false, 16.0);
    let f = show(&mut p, &o, 0.5);
    assert!((110..=145).contains(&red(&f, 50, 30)) && red(&f, 45, 30) > 180 && red(&f, 55, 30) < 75);
    assert!(red(&f, 64, 30) == 0, "the soft edge ends");

    // Half way between two moments the shape is half way too.
    o.feather = 0.0;
    o.keys = vec![OutlineKey { t: 0.0, points: part(0.0, 0.25) }, OutlineKey { t: 1.0, points: part(0.75, 0.25) }];
    let f = show(&mut p, &o, 0.5);
    assert_eq!((red(&f, 43, 30), red(&f, 47, 30), red(&f, 53, 30), red(&f, 57, 30)), (0, 255, 255, 0));
    // The shape lies on the whole picture, so cropping does not move it.
    let crop = Some(Crop { left: 0.25, ..Crop::default() });
    apply(&mut p, Command::SetClip { id, speed: None, crop, fade_in: None, fade_out: None }).unwrap();
    let f = r.frame(&p, 0.5, 1.0).unwrap();
    assert_eq!((red(&f, 38, 30), red(&f, 42, 30), red(&f, 48, 30), red(&f, 53, 30)), (0, 255, 255, 0));
}

#[test]
fn what_was_erased_can_come_back() {
    let (mut p, id) = square();
    let mut r = Renderer::new(".");
    let whole = r.frame(&p, 0.5, 1.0).unwrap();
    let wipe = |width, soft, restore| Wipe { points: vec![[0.0, 0.5], [1.0, 0.5]], width, soft, restore };
    let mut show = |p: &mut Project, erased: Vec<Wipe>| {
        apply(p, Command::SetErased { id, erased }).unwrap();
        r.frame(p, 0.5, 1.0).unwrap()
    };
    let red = |f: &tiny_skia::Pixmap, x, y| rgb(f, x, y)[0];
    // A line 10 pixels wide across the middle.
    let f = show(&mut p, vec![wipe(0.25, 0.0, false)]);
    assert_eq!((red(&f, 50, 30), red(&f, 50, 26), red(&f, 50, 22), red(&f, 50, 37)), (0, 0, 255, 255));
    let f = show(&mut p, vec![wipe(0.25, 0.0, false), wipe(0.5, 0.0, true)]);
    assert!(f.data() == whole.data(), "a wider stroke brings all of it back");
    let f = show(&mut p, vec![wipe(0.5, 1.0, false)]);
    let (middle, side, far) = (red(&f, 50, 30), red(&f, 50, 24), red(&f, 50, 15));
    assert!(middle < 50 && side > middle + 40 && side < 250 && far == 255, "{middle} {side} {far}");
    let f = show(&mut p, vec![wipe(0.5, 0.5, false), wipe(0.5, 0.5, true)]);
    let worst = f.data().iter().zip(whole.data()).map(|(a, b)| a.abs_diff(*b)).max();
    assert!(worst < Some(12), "the same soft stroke leaves no trace: {worst:?}");
    let f = show(&mut p, Vec::new());
    assert!(f.data() == whole.data());
    let bad = Command::SetErased { id, erased: vec![Wipe { points: Vec::new(), ..wipe(0.1, 0.0, false) }] };
    assert!(apply(&mut p, bad).is_err());
}

#[test]
fn particles_depend_on_the_moment_alone() {
    for kind in ParticleKind::ALL {
        let mut p = Project { width: 320, height: 180, ..small() };
        let all = Particles { kind, width: 320.0, height: 180.0, size: 3.0, ..Particles::default() };
        let id = add(&mut p, Content::Particles(all.clone()));
        let frame = |r: &mut Renderer, p: &Project, t: f32| r.frame(p, t, 1.0).unwrap().data().to_vec();
        let mut r = Renderer::new(".");
        let (early, late) = (frame(&mut r, &p, 0.2), frame(&mut r, &p, 0.7));
        assert!(early != late, "{kind:?} moves");
        assert!(late.chunks(4).filter(|c| c[0] > 20 || c[1] > 20).count() > 60, "{kind:?} shows");
        // Going back, or starting there, is the same picture.
        assert!(frame(&mut r, &p, 0.2) == early && frame(&mut Renderer::new("."), &p, 0.7) == late, "{kind:?}");
        // So is the second part of a clip that was cut.
        apply(&mut p, Command::Split { id, t: 0.5 }).unwrap();
        assert!(frame(&mut r, &p, 0.7) == late, "{kind:?}");
        let mut none = small();
        add(&mut none, Content::Particles(Particles { amount: 0.0, ..all }));
        assert!(frame(&mut r, &none, 0.5).chunks(4).all(|c| c[..3] == [0, 0, 0]), "{kind:?}");
    }
}

#[test]
fn depth_and_the_camera_draw_where_they_are_computed() {
    let mut p = Project { width: 400, height: 300, background: "#000000".into(), ..Project::default() };
    let id = add(&mut p, Content::Rect { width: 120.0, height: 90.0, color: "#ffffff".into(), radius: 0.0 });
    let set = |p: &mut Project, prop, value| apply(p, Command::Set { id, prop, value }).unwrap();
    set(&mut p, Prop::X, 170.0);
    set(&mut p, Prop::Rotation, 20.0);
    let mut r = Renderer::new(".");
    let flat = r.frame(&p, 0.0, 1.0).unwrap();
    // A camera that looks straight at it changes nothing that can be seen.
    apply(&mut p, Command::SetCamera { camera: Some(Camera::default()) }).unwrap();
    let same = r.frame(&p, 0.0, 1.0).unwrap();
    assert!(flat.data().iter().zip(same.data()).all(|(a, b)| a.abs_diff(*b) <= 2));

    set(&mut p, Prop::TiltY, 50.0);
    set(&mut p, Prop::TiltX, -25.0);
    set(&mut p, Prop::Z, -60.0);
    let mut camera = Camera::default();
    (camera.turn.value, camera.zoom.value, camera.x.value) = (15.0, 1.3, 20.0);
    apply(&mut p, Command::SetCamera { camera: Some(camera) }).unwrap();
    for zoom in [1.0, 0.5] {
        let frame = r.frame(&p, 0.0, zoom).unwrap();
        let plane = Plane::of(&p, &p.layers[0], 0.0).unwrap();
        // A little inside each edge it is white, and a little outside nothing is there.
        let lit = |u: f32, v: f32| {
            let [x, y] = plane.to_canvas([u, v]).unwrap();
            frame.pixel((x * zoom) as u32, (y * zoom) as u32).unwrap().red()
        };
        for (u, v) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0), (0.0, 1.0), (1.0, 0.0)] {
            assert_eq!(lit(u * 54.0, v * 39.0), 255, "{u} {v} at {zoom}");
            assert_eq!(lit(u * 66.0, v * 51.0), 0, "{u} {v} at {zoom}");
        }
    }
    // Close enough to pass the camera, what is still in front of it is drawn.
    set(&mut p, Prop::TiltY, 85.0);
    set(&mut p, Prop::Scale, 12.0);
    r.frame(&p, 0.0, 1.0).unwrap();
    // A project from before has neither depth nor camera.
    let old = serde_json::to_string(&Project::default()).unwrap();
    assert!(!old.contains("camera") && serde_json::from_str::<Project>(&old).unwrap().camera.is_none());
}

#[test]
fn text_can_be_see_through() {
    let alpha = |color: &str| {
        let mut p = Project { width: 200, height: 100, background: "#00000000".into(), ..Project::default() };
        let content = Content::Text { text: "■■".into(), size: 60.0, color: color.into(), font: String::new() };
        apply(&mut p, Command::AddLayer { layer: LayerSpec { content, ..LayerSpec::default() } }).unwrap();
        let pix = studio_render::Renderer::new(".").frame(&p, 0.0, 1.0).unwrap();
        pix.pixels().iter().map(|p| p.alpha()).max().unwrap()
    };
    assert_eq!(alpha("#ffffff"), 255);
    assert!((60..=68).contains(&alpha("#ffffff40")), "{}", alpha("#ffffff40"));
}

#[test]
fn a_child_is_drawn_with_its_parent_and_a_control_layer_is_not() {
    let mut p = Project { width: 200, height: 100, duration: 2.0, background: "#000000".into(), ..Project::default() };
    let content = Content::Rect { width: 20.0, height: 10.0, color: "#ff0000".into(), radius: 0.0 };
    let box_ = LayerSpec { content, x: Some(50.0), y: Some(50.0), ..LayerSpec::default() };
    let child = apply(&mut p, Command::AddLayer { layer: box_ }).unwrap().unwrap();
    let mut r = Renderer::new(".");
    let alone = r.frame(&p, 0.0, 1.0).unwrap();
    let control = LayerSpec { content: Content::Control {}, ..LayerSpec::default() };
    let parent = apply(&mut p, Command::AddLayer { layer: control }).unwrap().unwrap();
    apply(&mut p, Command::SetParent { id: child, parent: Some(parent), t: 0.0, fade: true }).unwrap();
    assert!(r.frame(&p, 0.0, 1.0).unwrap().data() == alone.data());
    // Half a turn around the middle of the canvas, and in the other way of drawing too.
    let red = |r: &mut Renderer, p: &Project, x, y| r.frame(p, 0.0, 1.0).unwrap().pixel(x, y).unwrap().red();
    apply(&mut p, Command::Set { id: parent, prop: Prop::Rotation, value: 180.0 }).unwrap();
    assert_eq!((red(&mut r, &p, 50, 50), red(&mut r, &p, 150, 50)), (0, 255));
    p.camera = Some(Camera::default());
    assert_eq!((red(&mut r, &p, 50, 50), red(&mut r, &p, 150, 50)), (0, 255));
    p.camera = None;
    apply(&mut p, Command::Set { id: parent, prop: Prop::Opacity, value: 0.5 }).unwrap();
    assert!((120..135).contains(&red(&mut r, &p, 150, 50)));
    apply(&mut p, Command::Set { id: parent, prop: Prop::Scale, value: 0.0 }).unwrap();
    assert_eq!(red(&mut r, &p, 100, 50), 0);
}
