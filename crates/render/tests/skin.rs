//! Skin is softened, and nothing else changes: not the eyes, hair, clothes or what is behind.
use studio_core::*;
use studio_render::cutout::{self, Find};
use studio_render::Renderer;
use tiny_skia::Pixmap;

const PORTRAIT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/astronaut.jpg");

fn project(content: Content, skin: Option<Skin>) -> Project {
    let mut p = Project { width: 512, height: 512, duration: 2.0, ..Project::default() };
    let layer = LayerSpec { content, scale: Some(1.0), ..LayerSpec::default() };
    let id = apply(&mut p, Command::AddLayer { layer }).unwrap().unwrap();
    apply(&mut p, Command::SetSkin { id, skin }).unwrap();
    p
}

/// The mean change of a pixel in a box, 0 to 255.
fn change(a: &Pixmap, b: &Pixmap, [x, y, w, h]: [u32; 4]) -> f32 {
    let mut sum = 0.0;
    for (x, y) in (y..y + h).flat_map(|y| (x..x + w).map(move |x| (x, y))) {
        let (a, b) = (a.pixel(x, y).unwrap(), b.pixel(x, y).unwrap());
        let d = |a: u8, b: u8| a.abs_diff(b) as f32;
        sum += (d(a.red(), b.red()) + d(a.green(), b.green()) + d(a.blue(), b.blue())) / 3.0;
    }
    sum / (w * h) as f32
}

/// How much neighbours differ in a box.
fn rough(a: &Pixmap, [x, y, w, h]: [u32; 4]) -> f32 {
    let g = |x, y| a.pixel(x, y).unwrap().green() as f32;
    let all = (y..y + h).flat_map(|y| (x..x + w).map(move |x| (x, y)));
    all.map(|(x, y)| (g(x, y) * 2.0 - g(x + 1, y) - g(x, y + 1)).abs()).sum::<f32>() / (w * h) as f32
}

const FOREHEAD: [u32; 4] = [206, 87, 30, 9];
const CHEEK: [u32; 4] = [194, 112, 14, 12];

#[test]
fn skin_changes_and_the_rest_stays() {
    let d = std::env::temp_dir().join(format!("studio-skin-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    std::fs::copy(PORTRAIT, d.join("a.jpg")).unwrap();
    cutout::picture(&d.join("a.jpg"), Find::Skin, &d.join("a.png")).unwrap();
    let image = || Content::Image { path: "a.jpg".into() };
    let skin = |smooth, even, light| Some(Skin { path: "a.png".into(), from: 0.0, to: 0.0, smooth, even, light });
    let draw = |skin| Renderer::new(&d).frame(&project(image(), skin), 0.0, 1.0).unwrap();
    let before = draw(None);
    let usual = draw(skin(Skin::smooth(), Skin::even(), Skin::light()));
    let most = draw(skin(1.0, 1.0, 1.0));
    if let Ok(folder) = std::env::var("LOOK") {
        let folder = std::path::Path::new(&folder);
        std::fs::copy(d.join("a.png"), folder.join("skin mask.png")).unwrap();
        for (name, p) in [("before", &before), ("usual", &usual), ("most", &most)] {
            p.save_png(folder.join(format!("skin {name}.png"))).unwrap();
        }
    }
    for (part, left) in [(FOREHEAD, 0.75), (CHEEK, 0.6)] {
        assert!(change(&before, &usual, part) > 1.0, "{part:?} {}", change(&before, &usual, part));
        let soft = draw(skin(1.0, 0.0, 0.0));
        let (now, was) = (rough(&soft, part), rough(&before, part));
        assert!(now < was * left, "{part:?} {now} {was}");
    }
    // Background, hair and the suit, even at the most.
    for part in [[330, 30, 60, 60], [20, 20, 60, 80], [60, 330, 60, 60], [200, 420, 60, 40], [225, 10, 30, 12]] {
        assert!(change(&before, &most, part) < 0.6, "{part:?} {}", change(&before, &most, part));
    }
    // The lips stay pinker than the chin: more blue beside the same green.
    let pink = |p: &Pixmap, [x, y, w, h]: [u32; 4]| {
        let all = (y..y + h).flat_map(|y| (x..x + w).map(move |x| (x, y)));
        all.map(|(x, y)| p.pixel(x, y).unwrap()).map(|c| c.blue() as f32 - c.green() as f32).sum::<f32>()
            / (w * h) as f32
    };
    let more = |p| pink(p, [215, 149, 14, 4]) - pink(p, [212, 160, 20, 8]);
    assert!(more(&usual) > more(&before) * 0.7, "{} {}", more(&usual), more(&before));
    // A picture without people says so.
    image::RgbImage::from_fn(300, 200, |x, y| image::Rgb([x as u8, y as u8, 200])).save(d.join("sky.png")).unwrap();
    let none = cutout::picture(&d.join("sky.png"), Find::Skin, &d.join("none.png")).unwrap_err();
    assert!(none.contains("no skin") && !d.join("none.png").exists());
    // Nothing asked, nothing done.
    assert_eq!(draw(skin(0.0, 0.0, 0.0)).data(), before.data());
    std::fs::remove_dir_all(&d).ok();
}

#[test]
fn skin_follows_a_video() {
    let d = std::env::temp_dir().join(format!("studio-skin-video-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    // The person moves right by 40 pixels a second.
    let made = std::process::Command::new("ffmpeg")
        .args(["-v", "error", "-y", "-loop", "1", "-i", PORTRAIT, "-t", "2", "-r", "30"])
        .args(["-vf", "pad=640:512:0:0,crop=512:512:'80-40*t':0", "-c:v", "libx264", "-crf", "12"])
        .args(["-pix_fmt", "yuv420p"])
        .arg(d.join("v.mp4"))
        .status()
        .unwrap();
    assert!(made.success());
    cutout::video(&d.join("v.mp4"), Find::Skin, (0.5, 2.0), &d.join("s.mp4"), &mut |_| true).unwrap();
    let content = || serde_json::from_value(serde_json::json!({ "type": "video", "path": "v.mp4" })).unwrap();
    let skin = Skin { path: "s.mp4".into(), from: 0.5, to: 2.0, smooth: 1.0, even: 0.5, light: 0.3 };
    let (plain, done) = (project(content(), None), project(content(), Some(skin)));
    let mut r = Renderer::new(&d);
    for t in [0.6, 1.5] {
        let (a, b) = (r.frame(&plain, t, 1.0).unwrap(), Renderer::new(&d).frame(&done, t, 1.0).unwrap());
        let on = |[x, y, w, h]: [u32; 4]| [(x as f32 - 80.0 + 40.0 * t) as u32, y, w, h];
        assert!(change(&a, &b, on(CHEEK)) > 3.0, "{t} {}", change(&a, &b, on(CHEEK)));
        assert!(change(&a, &b, on([330, 30, 60, 60])) < 1.0, "{t}");
    }
    std::fs::remove_dir_all(&d).ok();
}
