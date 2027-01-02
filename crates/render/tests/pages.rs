//! Pages as a PDF and as pictures. The PDF is read by another program where there is one.
use std::process::Command as Run;
use studio_core::*;
use studio_render::{export_pdf, export_pictures, Renderer};

fn project() -> Project {
    let mut p = Project { width: 1240, height: 1754, background: "#fdf6e3".into(), ..Project::default() };
    let text = |p: &mut Project, s: &str| {
        let content = Content::Text { text: s.into(), size: 160.0, color: "#1b2740".into(), font: String::new() };
        apply(p, Command::AddLayer { layer: LayerSpec { content, ..Default::default() } }).unwrap();
    };
    text(&mut p, "الصفحة الأولى");
    apply(&mut p, Command::AddPage { name: None }).unwrap();
    apply(&mut p, Command::Resize { width: 1920, height: 1080 }).unwrap();
    text(&mut p, "Second");
    // Nothing behind it, which is white on paper.
    apply(&mut p, Command::AddPage { name: None }).unwrap();
    p.background = "#00000000".into();
    // So much in it that it is kept as a JPEG.
    let here = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/astronaut.jpg");
    let content = Content::Image { path: here.into() };
    let layer = LayerSpec { content, scale: Some(1.8), ..Default::default() };
    apply(&mut p, Command::AddLayer { layer }).unwrap();
    p
}

#[test]
fn every_page_is_in_the_pdf_as_it_looks() {
    let d = std::env::temp_dir().join(format!("studio-pages-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    let p = project();
    let ids = p.page_ids();
    let file = d.join("a.pdf");
    let mut steps = 0;
    let tell = &mut |_| {
        steps += 1;
        true
    };
    export_pdf(&p, &d, &ids, false, &file, tell).unwrap();
    assert!(steps >= 3);
    let data = std::fs::read(&file).unwrap();
    assert!(data.starts_with(b"%PDF-"));
    let has = |s: &str| data.windows(s.len()).filter(|w| *w == s.as_bytes()).count();
    assert_eq!(has("/MediaBox"), 3);
    assert_eq!((has("/FlateDecode"), has("/DCTDecode")), (2, 1), "only the photo loses anything");

    // Stopped or without a page, it leaves nothing.
    let other = d.join("b.pdf");
    assert_eq!(export_pdf(&p, &d, &ids, false, &other, &mut |_| false).unwrap_err(), "cancelled");
    assert!(export_pdf(&p, &d, &[], false, &other, &mut |_| true).is_err());
    assert_eq!(std::fs::read_dir(&d).unwrap().count(), 1);

    if Run::new("pdftoppm").arg("-v").output().is_ok() {
        // A4 at 150 dots per inch is the canvas itself; the others are 144.
        for (i, (id, dots, size)) in [(ids[0], 150, (1240, 1754)), (ids[1], 144, (1920, 1080))].iter().enumerate() {
            let page = (i + 1).to_string();
            let out = d.join(format!("p{i}"));
            let args = ["-png", "-singlefile", "-r", &dots.to_string(), "-f", &page, "-l", &page];
            assert!(Run::new("pdftoppm").args(args).arg(&file).arg(&out).status().unwrap().success());
            let read = image::open(out.with_extension("png")).unwrap().to_rgb8();
            assert_eq!(read.dimensions(), *size);
            let page = p.with_page(*id).unwrap();
            let frame = Renderer::new(&d).frame(&page, page.best_moment(), 1.0).unwrap();
            let off = read
                .pixels()
                .zip(frame.pixels())
                .filter(|(a, b)| [b.red(), b.green(), b.blue()].iter().zip(a.0).any(|(x, y)| x.abs_diff(y) > 40));
            let off = off.count() as f32 / (size.0 * size.1) as f32;
            assert!(off < 0.005, "{off} of page {i} differs");
        }
    }
    let _ = std::fs::remove_dir_all(d);
}

#[test]
fn pages_are_sharper_for_print() {
    let d = std::env::temp_dir().join(format!("studio-page-pictures-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    let p = project();
    let files: Vec<_> = p.page_ids().into_iter().take(2).map(|id| (d.join(format!("{id}.png")), id)).collect();
    export_pictures(&p, &d, &files, true, &mut |_| true).unwrap();
    let size = |i: usize| image::image_dimensions(&files[i].0).unwrap();
    assert_eq!(size(0), (2480, 3508));
    assert_eq!(size(1), (4000, 2250));
    assert_eq!(std::fs::read_dir(&d).unwrap().count(), 2);
    let _ = std::fs::remove_dir_all(d);
}

#[test]
fn words_of_a_pdf_can_be_copied_unless_they_are_hidden() {
    let d = std::env::temp_dir().join(format!("studio-pdf-words-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    let mut p = Project { width: 1000, height: 1000, background: "#ffffff".into(), ..Project::default() };
    let add = |p: &mut Project, content: Content, y: f32| {
        let layer = LayerSpec { content, y: Some(y), ..Default::default() };
        apply(p, Command::AddLayer { layer }).unwrap().unwrap()
    };
    let text = |s: &str| Content::Text { text: s.into(), size: 50.0, color: "#112233".into(), font: String::new() };
    add(&mut p, text("مرحبا بكم في العرض\nسنة 2024 كانت جميلة"), 150.0);
    add(&mut p, text("Hello wide world"), 350.0);
    let turned = add(&mut p, text("Turned around"), 600.0);
    apply(&mut p, Command::Set { id: turned, prop: Prop::Rotation, value: 30.0 }).unwrap();
    // Covered, in the colour of the page, and made unreadable.
    add(&mut p, text("Secret"), 800.0);
    add(&mut p, Content::Rect { width: 400.0, height: 90.0, color: "#000000".into(), radius: 0.0 }, 800.0);
    add(&mut p, Content::Text { text: "Pale".into(), size: 50.0, color: "#ffffff".into(), font: String::new() }, 900.0);
    let blurred = add(&mut p, text("Blurred"), 960.0);
    let effects = vec![Effect::Pixelate { size: 20.0 }];
    apply(&mut p, Command::SetEffects { id: blurred, effects }).unwrap();

    let file = d.join("words.pdf");
    export_pdf(&p, &d, &p.page_ids(), false, &file, &mut |_| true).unwrap();
    if let Ok(run) = Run::new("pdftotext").args(["-layout", "-enc", "UTF-8"]).arg(&file).arg("-").output() {
        let said = String::from_utf8(run.stdout).unwrap();
        for words in ["مرحبا بكم في العرض", "جميلة", "2024", "Hello wide world", "Tur"] {
            assert!(said.contains(words), "{words} is not in {said}");
        }
        for hidden in ["Secret", "Pale", "Blurred"] {
            assert!(!said.contains(hidden), "{said}");
        }
        // Each word is where it is drawn.
        let run = Run::new("pdftotext").arg("-bbox").arg(&file).arg("-").output().unwrap();
        let boxes = String::from_utf8(run.stdout).unwrap();
        // Not every pdftotext can tell places; words.rs tests them as well.
        if boxes.contains("<word") {
            let line = boxes.lines().find(|l| l.contains(">Hello<")).unwrap();
            let side = |name: &str| -> f32 {
                let from = line.find(name).unwrap() + name.len() + 2;
                line[from..].split('"').next().unwrap().parse().unwrap()
            };
            // 144 pixels are an inch of 72 points. The line begins about 200 pixels left of the middle.
            assert!((side("xMin") * 2.0 - 300.0).abs() < 40.0 && (side("yMin") * 2.0 - 320.0).abs() < 30.0, "{line}");
        }
    }
    if std::env::var_os("KEEP").is_none() {
        let _ = std::fs::remove_dir_all(d);
    }
}
