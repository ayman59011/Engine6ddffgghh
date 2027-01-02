//! SVG pictures.
use studio_core::*;
use studio_render::{media, vector, Renderer};

#[test]
fn a_drawing_stays_sharp_and_opens_no_other_files() {
    let d = std::env::temp_dir().join(format!("studio-svg-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    let write = |name: &str, s: &str| {
        let path = d.join(name);
        std::fs::write(&path, s).unwrap();
        path
    };
    image::RgbImage::from_pixel(8, 8, image::Rgb([255, 0, 0])).save(d.join("secret.png")).unwrap();
    let open = r##"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink""##;
    let circle =
        write("c.svg", &format!(r##"{open} viewBox="0 0 24 12"><rect width="12" height="12" fill="#00f"/></svg>"##));
    assert_eq!(media::dimensions(&circle).unwrap(), (1000, 500));
    let mut p = Project { width: 1600, height: 900, background: "#ffffff".into(), ..Project::default() };
    let content = Content::Image { path: "c.svg".into() };
    apply(&mut p, Command::AddLayer { layer: LayerSpec { content, scale: Some(3.0), ..Default::default() } }).unwrap();
    let frame = Renderer::new(&d).frame(&p, 0.0, 1.0).unwrap();
    // Its edge is in the middle, and hardly any pixel is between the two colours.
    let row: Vec<u8> = (0..1600).map(|x| frame.pixel(x, 450).unwrap().red()).collect();
    assert!(row[790] == 0 && row[810] == 255 && row.iter().filter(|v| (1..255).contains(*v)).count() <= 2);

    let text = write(
        "t.svg",
        &format!(
            r##"{open} width="200" height="100"><text x="180" y="60" font-size="40" direction="rtl">مرحبا</text></svg>"##
        ),
    );
    let dark =
        |path: &std::path::Path| vector::draw(path, 1.0).unwrap().pixels().iter().filter(|p| p.alpha() > 128).count();
    assert!(dark(&text) > 2000);
    let away = d.join("secret.png");
    for name in ["secret.png".to_string(), away.display().to_string(), format!("file://{}", away.display())] {
        let s = format!(r##"{open} width="20" height="20"><image width="20" height="20" xlink:href="{name}"/></svg>"##);
        assert_eq!(dark(&write("i.svg", &s)), 0, "{name}");
    }
    for bad in ["", "<svg", "<html></html>", "\0\0", &format!(r##"{open} width="0" height="5"/>"##)] {
        assert!(media::dimensions(&write("b.svg", bad)).is_err(), "{bad}");
    }
    let deep = format!("{open} width=\"9\" height=\"9\">{}{}</svg>", "<g>".repeat(50_000), "</g>".repeat(50_000));
    let _ = media::dimensions(&write("deep.svg", &deep));
    let _ = std::fs::remove_dir_all(d);
}
