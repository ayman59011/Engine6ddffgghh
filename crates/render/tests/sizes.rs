//! One project in several picture sizes.
use studio_core::*;
use studio_render::{export_sizes, resized, Options, Renderer};
use tiny_skia::{Color, Pixmap};

fn add(p: &mut Project, content: Content, scale: f32) -> u64 {
    let layer = LayerSpec { content, scale: Some(scale), ..LayerSpec::default() };
    apply(p, Command::AddLayer { layer }).unwrap().unwrap()
}

fn rgb(p: &Pixmap, x: u32, y: u32) -> [u8; 3] {
    let c = p.pixel(x.min(p.width() - 1), y.min(p.height() - 1)).unwrap();
    [c.red(), c.green(), c.blue()]
}

fn corners(p: &Pixmap) -> [[u8; 3]; 4] {
    let (w, h) = (p.width(), p.height());
    [rgb(p, 1, 1), rgb(p, w - 2, 1), rgb(p, 1, h - 2), rgb(p, w - 2, h - 2)]
}

#[test]
fn every_size_is_filled_and_the_project_stays_as_it_was() {
    let d = std::env::temp_dir().join(format!("studio-sizes-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    let mut photo = Pixmap::new(320, 180).unwrap();
    photo.fill(Color::from_rgba8(200, 40, 40, 255));
    photo.save_png(d.join("wide.png")).unwrap();
    let mut photo = Pixmap::new(90, 160).unwrap();
    photo.fill(Color::from_rgba8(40, 40, 200, 255));
    photo.save_png(d.join("tall.png")).unwrap();

    let mut p =
        Project { width: 160, height: 90, fps: 5, duration: 0.6, background: "#000000".into(), ..Project::default() };
    let wide = add(&mut p, Content::Image { path: "wide.png".into() }, 0.5);
    let badge = add(&mut p, Content::Rect { width: 20.0, height: 20.0, color: "#00ff00".into(), radius: 0.0 }, 1.0);
    for (prop, value) in [(Prop::X, 145.0), (Prop::Y, 15.0)] {
        apply(&mut p, Command::Set { id: badge, prop, value }).unwrap();
    }
    let before = serde_json::to_string(&p).unwrap();
    let mut r = Renderer::new(&d);
    let covering = r.covering(&p).unwrap();
    assert_eq!(covering.iter().map(|c| c.0).collect::<Vec<_>>(), [wide], "the badge covers nothing");
    for size in [(90, 160), (100, 100), (80, 100), (160, 90), (320, 90)] {
        let new = resized(&p, size, &covering).unwrap();
        let f = r.frame(&new, 0.1, 1.0).unwrap();
        assert_eq!((f.width(), f.height()), size);
        assert!(corners(&f).iter().all(|c| c[0] > 150), "{size:?}: {:?}", corners(&f));
        // All of the badge is there.
        let green = f.pixels().iter().filter(|c| c.green() > 200 && c.red() < 60).count() as f32;
        let k = (size.0 as f32 / 160.0).min(size.1 as f32 / 90.0);
        assert!((green - 400.0 * k * k).abs() < 60.0 * k.max(1.0), "{size:?}: {green}");
        // Without filling there are bars.
        let plain = r.frame(&resized(&p, size, &Vec::new()).unwrap(), 0.1, 1.0).unwrap();
        assert_eq!(corners(&plain).iter().all(|c| c[0] > 150), size == (160, 90));
    }

    // A tall picture that filled a wide canvas is not made larger than it needs to be.
    let mut q = Project { width: 160, height: 90, ..Project::default() };
    let tall = add(&mut q, Content::Image { path: "tall.png".into() }, 160.0 / 90.0);
    let covering = r.covering(&q).unwrap();
    let new = resized(&q, (90, 160), &covering).unwrap();
    let scale = new.layer(tall).unwrap().scale.at(0.0);
    assert!((0.95..1.05).contains(&scale), "{scale}");

    // One that only fits inside, with bars beside it, reaches the edges of the others too.
    let mut q = Project { width: 160, height: 90, ..Project::default() };
    let tall = add(&mut q, Content::Image { path: "tall.png".into() }, 90.0 / 160.0);
    let covering = r.covering(&q).unwrap();
    for (size, expected) in [((90, 160), 1.0), ((90, 90), 0.5625), ((45, 160), 0.5)] {
        let scale = resized(&q, size, &covering).unwrap().layer(tall).unwrap().scale.at(0.0);
        assert!((scale - expected).abs() < 0.01, "{size:?}: {scale}");
    }

    let files: Vec<_> =
        [(90, 160), (100, 100)].map(|s: (u32, u32)| (d.join(format!("{}x{}.mp4", s.0, s.1)), s)).to_vec();
    let mut last = 0.0;
    export_sizes(&p, &d, &files, true, Options::default(), &mut |done| {
        assert!(done >= last && done <= 1.0);
        last = done;
        true
    })
    .unwrap();
    for (file, (w, h)) in &files {
        let out = std::process::Command::new("ffprobe")
            .args(["-v", "error", "-show_entries", "stream=width,height", "-of", "csv=p=0"])
            .arg(file)
            .output()
            .unwrap();
        assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), format!("{w},{h}"));
    }
    assert_eq!(serde_json::to_string(&p).unwrap(), before);

    // Cancelled in the second file, the first one stays.
    files.iter().for_each(|f| std::fs::remove_file(&f.0).unwrap());
    let stop = export_sizes(&p, &d, &files, true, Options::default(), &mut |done| done <= 0.5);
    assert_eq!(stop.unwrap_err(), "cancelled");
    assert!(files[0].0.exists() && !files[1].0.exists());
    drop(r);
    let _ = std::fs::remove_dir_all(d);
}
