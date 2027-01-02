//! People are told from what is behind them, in a picture and through a video.
use studio_core::*;
use studio_render::cutout::{self, Find};
use studio_render::Renderer;

/// A public NASA portrait: an astronaut, with a flag and a shuttle behind her.
const PORTRAIT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/astronaut.jpg");

fn project(content: Content, cutout: Cutout) -> Project {
    let mut p = Project { width: 512, height: 512, duration: 2.0, background: "#00ff00".into(), ..Project::default() };
    let layer = LayerSpec { content, scale: Some(1.0), ..LayerSpec::default() };
    let id = apply(&mut p, Command::AddLayer { layer }).unwrap().unwrap();
    apply(&mut p, Command::SetCutout { id, cutout: Some(cutout) }).unwrap();
    p
}

/// Whether the green behind everything shows.
fn bare(pix: &tiny_skia::Pixmap, x: u32, y: u32) -> bool {
    let c = pix.pixel(x, y).unwrap();
    c.green() > 200 && c.red() < 60 && c.blue() < 60
}

fn check(pix: &tiny_skia::Pixmap, at: (i32, i32)) {
    let p = |x: i32, y: i32| bare(pix, (x + at.0) as u32, (y + at.1) as u32);
    for (x, y) in [(225, 110), (225, 40), (100, 330), (190, 400)] {
        assert!(!p(x, y), "the person is gone at {x} {y}");
    }
    for (x, y) in [(330, 60), (90, 60), (460, 200), (420, 100)] {
        assert!(p(x, y), "the background is still there at {x} {y}");
    }
}

#[test]
fn a_person_stays_and_the_background_goes() {
    let d = std::env::temp_dir().join(format!("studio-cutout-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    std::fs::copy(PORTRAIT, d.join("a.jpg")).unwrap();
    cutout::picture(&d.join("a.jpg"), Find::People, &d.join("a.png")).unwrap();
    let cut = |path: &str, blur| Cutout { path: path.into(), from: 0.5, to: 2.0, blur, edge: 0.0 };
    let image = Content::Image { path: "a.jpg".into() };
    let mut p = project(image, cut("a.png", 0.0));
    let pix = Renderer::new(&d).frame(&p, 0.0, 1.0).unwrap();
    check(&pix, (0, 0));

    // Blurred, the background is there without its details, up to the sides.
    let sharp = image::open(PORTRAIT).unwrap().to_rgb8();
    apply(&mut p, Command::SetCutout { id: 1, cutout: Some(cut("a.png", 30.0)) }).unwrap();
    let soft = Renderer::new(&d).frame(&p, 0.0, 1.0).unwrap();
    assert!((0..512).all(|i| !bare(&soft, i, 0) && !bare(&soft, 511, i)));
    let rough = |at: &dyn Fn(u32, u32) -> i32| (0..40).map(|i| (at(10, 20 + i) - at(10, 21 + i)).abs()).sum::<i32>();
    let before = rough(&|x, y| sharp.get_pixel(x, y)[0] as i32);
    let after = rough(&|x, y| soft.pixel(x, y).unwrap().red() as i32);
    assert!(after * 4 < before, "{before} {after}");
    assert!((soft.pixel(225, 110).unwrap().red() as i32 - sharp.get_pixel(225, 110)[0] as i32).abs() < 8);

    // The person moves right by 40 pixels a second.
    let run = std::process::Command::new("ffmpeg")
        .args(["-v", "error", "-y", "-loop", "1", "-r", "25", "-t", "2", "-i", PORTRAIT])
        .args(["-vf", "split[a][b];[a]hflip,boxblur=40[a];[a][b]overlay=x=40*t"])
        .arg(d.join("v.mp4"))
        .status()
        .unwrap();
    assert!(run.success());
    let mut parts = Vec::new();
    let tell = &mut |p| {
        parts.push(p);
        true
    };
    cutout::video(&d.join("v.mp4"), Find::People, (0.5, 2.0), &d.join("v cut.mp4"), tell).unwrap();
    assert!(parts.len() > 40 && *parts.last().unwrap() > 0.95);
    let p = project(Content::Video { path: "v.mp4".into(), offset: 0.5, volume: 1.0 }, cut("v cut.mp4", 0.0));
    let mut r = Renderer::new(&d);
    for t in [0.0f32, 1.0, 1.4, 1.9] {
        // After its end the last frame stays.
        let moved = ((t + 0.5).min(1.96) * 40.0) as i32;
        check(&r.frame(&p, t, 1.0).unwrap(), (moved, 0));
    }
    assert_eq!(
        cutout::video(&d.join("v.mp4"), Find::People, (0.0, 2.0), &d.join("no.mp4"), &mut |_| false).unwrap_err(),
        "cancelled"
    );
    assert!(!d.join("no.mp4").exists() && !d.join("no.part.mp4").exists());
    std::fs::remove_dir_all(d).unwrap();
}
