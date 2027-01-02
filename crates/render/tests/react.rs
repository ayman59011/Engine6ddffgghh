//! Layers that move with sound.
use std::path::{Path, PathBuf};
use studio_core::*;
use studio_render::{export, Renderer};
use tiny_skia::Pixmap;

/// Four seconds: a low tone from 0.5 to 1, a high one from 2 to 2.5, silence otherwise.
fn sound(dir: &Path) -> PathBuf {
    let rate = 22050u32;
    let samples = (0..rate * 4).map(|i| {
        let t = i as f32 / rate as f32;
        let tone = |hz: f32, from: f32| {
            let fade = ((t - from) * 100.0).min((from + 0.5 - t) * 100.0).clamp(0.0, 1.0);
            (t * hz * std::f32::consts::TAU).sin() * 0.4 * fade
        };
        ((tone(65.0, 0.5) + tone(6000.0, 2.0)) * 32767.0) as i16
    });
    let data: Vec<u8> = samples.flat_map(|s| s.to_le_bytes()).collect();
    let mut wav = b"RIFF".to_vec();
    wav.extend((36 + data.len() as u32).to_le_bytes());
    wav.extend(b"WAVEfmt ");
    wav.extend(16u32.to_le_bytes());
    wav.extend([1, 0, 1, 0]);
    wav.extend(rate.to_le_bytes());
    wav.extend((rate * 2).to_le_bytes());
    wav.extend([2, 0, 16, 0]);
    wav.extend(b"data");
    wav.extend((data.len() as u32).to_le_bytes());
    wav.extend(data);
    let file = dir.join("tones.wav");
    std::fs::write(&file, wav).unwrap();
    file
}

fn folder(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("react-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    sound(&dir);
    dir
}

fn add(p: &mut Project, content: Content) -> u64 {
    apply(p, Command::AddLayer { layer: LayerSpec { content, ..LayerSpec::default() } }).unwrap().unwrap()
}

fn page() -> (Project, u64, u64) {
    let mut p = Project { width: 320, height: 240, duration: 4.0, background: "#000000".into(), ..Project::default() };
    let music = add(&mut p, Content::Audio { path: "tones.wav".into(), offset: 0.0, volume: 1.0 });
    let card = add(&mut p, Content::Rect { width: 100.0, height: 60.0, color: "#808080".into(), radius: 0.0 });
    (p, music, card)
}

/// Width of what is lit, and how bright its middle is.
fn lit(pix: &Pixmap) -> (usize, u8) {
    let w = pix.width() as usize;
    let row = &pix.pixels()[w * 120..w * 121];
    (row.iter().filter(|p| p.red() > 8).count(), row[w / 2].red())
}

#[test]
fn each_part_of_the_sound_moves_what_follows_it() {
    let dir = folder("parts");
    let mut r = Renderer::new(&dir);
    let (mut p, music, card) = page();
    let mut wide = |p: &Project, t: f32| lit(&r.frame(p, t, 1.0).unwrap());
    let still = React { smooth: 0.0, size: 1.0, ..React::default() };
    let mut set = |p: &mut Project, react: React| apply(p, Command::SetReact { id: card, react: Some(react) }).unwrap();
    for (part, low, high) in [(Part::Whole, 200, 200), (Part::Bass, 200, 100), (Part::Treble, 100, 200)] {
        set(&mut p, React { part, ..still.clone() });
        let seen = [0.2, 0.75, 1.5, 2.25, 3.5].map(|t| wide(&p, t).0);
        let wanted = [100, low, 100, high, 100];
        assert!(seen.iter().zip(wanted).all(|(a, b)| a.abs_diff(b) <= 4), "{part:?}: {seen:?}, not {wanted:?}");
    }
    // Fading and glowing, and a slow end when it is smooth.
    set(&mut p, React { size: 0.0, opacity: 0.5, part: Part::Whole, ..still.clone() });
    assert!((60..68).contains(&wide(&p, 0.2).1) && (124..132).contains(&wide(&p, 0.75).1));
    set(&mut p, React { size: 0.0, glow: 1.0, part: Part::Whole, ..still.clone() });
    assert!(wide(&p, 0.2).1 == 128 && wide(&p, 0.75).1 > 150);
    set(&mut p, React { smooth: 1.0, ..still.clone() });
    let after = [1.05, 1.3, 1.6].map(|t| wide(&p, t).0);
    assert!(after[0] > after[1] && after[1] > after[2] && after[2] > 104, "{after:?}");
    // A muted sound counts only for what follows it by name.
    set(&mut p, still.clone());
    let quiet = Flags { muted: Some(true), ..Flags::default() };
    apply(&mut p, Command::SetFlags { id: music, flags: quiet }).unwrap();
    assert_eq!(wide(&p, 0.75).0, 100);
    set(&mut p, React { sound: music, ..still.clone() });
    assert!(wide(&p, 0.75).0 > 196);
    // One whose sound is gone stands still, and a file that is not there is silent.
    apply(&mut p, Command::RemoveLayer { id: music }).unwrap();
    assert_eq!(wide(&p, 0.75).0, 100);
    add(&mut p, Content::Audio { path: "gone.wav".into(), offset: 0.0, volume: 1.0 });
    assert_eq!(wide(&p, 0.75).0, 100);
    assert!(apply(&mut p, Command::SetReact { id: card, react: Some(React { size: 9.0, ..still }) }).is_err());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn what_goes_along_with_a_layer_moves_with_the_sound_too() {
    let dir = folder("along");
    let mut r = Renderer::new(&dir);
    let (mut p, _, card) = page();
    let control = add(&mut p, Content::Control {});
    apply(&mut p, Command::SetParent { id: card, parent: Some(control), t: 0.0, fade: false }).unwrap();
    let react = React { smooth: 0.0, size: 0.5, ..React::default() };
    apply(&mut p, Command::SetReact { id: control, react: Some(react) }).unwrap();
    let seen = [0.2, 0.75].map(|t| lit(&r.frame(&p, t, 1.0).unwrap()).0);
    assert!(seen[0].abs_diff(100) <= 1 && seen[1].abs_diff(150) <= 3, "{seen:?}");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn waves_show_the_pitches() {
    let dir = folder("waves");
    let mut r = Renderer::new(&dir);
    let look = std::env::var_os("LOOK").map(PathBuf::from);
    let (mut p, music, card) = page();
    apply(&mut p, Command::RemoveLayer { id: card }).unwrap();
    for kind in WaveKind::ALL {
        let mut q = p.clone();
        let wave = Wave { kind, sound: music, width: 320.0, height: 240.0, smooth: 0.0, count: 24, ..Wave::default() };
        add(&mut q, Content::Wave(wave));
        let mut light = |t: f32| {
            let pix = r.frame(&q, t, 1.0).unwrap();
            if let Some(d) = &look {
                pix.save_png(d.join(format!("wave {kind:?} {t}.png"))).unwrap();
            }
            let part = |from: u32, to: u32| {
                let on = |x: u32| (0..240).filter(|y| pix.pixel(x, *y).is_some_and(|c| c.red() > 128)).count();
                (from..to).map(on).sum::<usize>()
            };
            if kind == WaveKind::Circle {
                (part(0, 160), part(160, 320))
            } else {
                (part(0, 107), part(213, 320))
            }
        };
        let (quiet, low, high) = (light(0.2), light(0.75), light(2.25));
        match kind {
            WaveKind::Bars | WaveKind::Mirror => {
                assert!(low.0 > quiet.0 * 2 && low.1 < quiet.1 * 3 / 2, "{kind:?} {quiet:?} {low:?}");
                assert!(high.1 > quiet.1 * 2 && high.0 < quiet.0 * 3 / 2, "{kind:?} {quiet:?} {high:?}");
            }
            WaveKind::Line => assert!(low.0 > quiet.0 * 3 / 2, "{quiet:?} {low:?}"),
            WaveKind::Circle => assert!(low.0 > quiet.0 && low.0.abs_diff(low.1) < 60, "{quiet:?} {low:?}"),
        }
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn an_exported_video_moves_like_the_preview() {
    let dir = folder("export");
    let (mut p, _, card) = page();
    let react = React { smooth: 0.2, size: 1.0, ..React::default() };
    apply(&mut p, Command::SetReact { id: card, react: Some(react) }).unwrap();
    let file = dir.join("out.mp4");
    export(&p, &dir, &file, studio_render::Options::default(), &mut |_| true).unwrap();
    let mut r = Renderer::new(&dir);
    let mut film = Project { width: 320, height: 240, duration: 4.0, ..Project::default() };
    film.fps = p.fps;
    add(&mut film, Content::Video { path: "out.mp4".into(), offset: 0.0, volume: 1.0 });
    for i in [10, 20, 31, 45] {
        let t = (i as f32 + 0.1) / p.fps as f32;
        let (a, b) =
            (lit(&r.frame(&p, i as f32 / p.fps as f32, 1.0).unwrap()).0, lit(&r.frame(&film, t, 1.0).unwrap()).0);
        assert!(a.abs_diff(b) <= 8, "frame {i}: {a} and {b}");
    }
    let _ = std::fs::remove_dir_all(dir);
}
