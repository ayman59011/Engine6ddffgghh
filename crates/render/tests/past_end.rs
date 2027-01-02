//! A clip that is longer than its file stays on the last frame.
use studio_core::*;
use studio_render::Renderer;

#[test]
fn the_last_frame_stays_after_the_end_of_a_file() {
    let d = std::env::temp_dir().join(format!("studio-past-end-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    // One red second, then one blue second, with five seconds of sound.
    let run = std::process::Command::new("ffmpeg")
        .args(["-v", "error", "-y", "-f", "lavfi", "-i", "color=red:s=64x64:r=25:d=1"])
        .args(["-f", "lavfi", "-i", "color=blue:s=64x64:r=25:d=1", "-f", "lavfi", "-i", "sine=d=5"])
        .args(["-filter_complex", "[0][1]concat=n=2[v]", "-map", "[v]", "-map", "2", "-pix_fmt", "yuv420p"])
        .arg(d.join("v.mp4"))
        .status()
        .unwrap();
    assert!(run.success());
    let mut p = Project { width: 64, height: 64, duration: 12.0, ..Project::default() };
    let content = Content::Video { path: "v.mp4".into(), offset: 0.0, volume: 1.0 };
    let layer = LayerSpec { content, scale: Some(1.0), end: Some(12.0), ..LayerSpec::default() };
    apply(&mut p, Command::AddLayer { layer }).unwrap();
    let blue = |r: &mut Renderer, p: &Project, t: f32| {
        let c = r.frame(p, t, 1.0).unwrap().pixel(32, 32).unwrap();
        c.blue() > 150 && c.red() < 80
    };
    // Played through, and opened straight after the end.
    let mut r = Renderer::new(&d);
    assert!(!blue(&mut r, &p, 0.5));
    for t in [1.5, 2.5, 4.0, 7.0, 11.9, 1.5] {
        assert!(blue(&mut r, &p, t), "{t}");
    }
    assert!(!blue(&mut r, &p, 0.5));
    assert!(blue(&mut Renderer::new(&d), &p, 11.0));
    p.layers[0].reverse = true;
    let mut r = Renderer::new(&d);
    assert!(blue(&mut r, &p, 0.0) && blue(&mut r, &p, 9.0) && !blue(&mut r, &p, 11.5));
    // Windows can hold the video for a moment longer than its reader lives.
    drop(r);
    let _ = std::fs::remove_dir_all(d);
}
