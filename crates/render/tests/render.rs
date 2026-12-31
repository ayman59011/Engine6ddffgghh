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
    add(&mut p, Content::Text { text: "مرحبا".into(), size: 30.0, color: "#ffffff".into() });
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
