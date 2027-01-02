//! Text along a line that bends.
use studio_core::*;
use studio_render::Renderer;
use tiny_skia::Pixmap;

fn text(words: &str, font: &str, path: Option<TextPath>, along: f32) -> Project {
    let mut p = Project { width: 800, height: 600, duration: 2.0, background: "#ffffff".into(), ..Project::default() };
    let content = Content::Text { text: words.into(), size: 60.0, color: "#000000".into(), font: font.into() };
    let layer = LayerSpec { content, ..LayerSpec::default() };
    let id = apply(&mut p, Command::AddLayer { layer }).unwrap().unwrap();
    apply(&mut p, Command::SetTextPath { id, path }).unwrap();
    apply(&mut p, Command::Set { id, prop: Prop::Along, value: along }).unwrap();
    p
}

/// Left, top, right and bottom of the ink, how much there is, and in how many pieces.
fn ink(pix: &Pixmap) -> ([usize; 4], f32, usize) {
    let (w, h) = (pix.width() as usize, pix.height() as usize);
    let dark: Vec<f32> = pix.pixels().iter().map(|p| 1.0 - p.red() as f32 / 255.0).collect();
    let mut b = [w, h, 0, 0];
    let mut seen = vec![false; w * h];
    let mut pieces = 0;
    for i in 0..w * h {
        if dark[i] < 0.3 {
            continue;
        }
        b = [b[0].min(i % w), b[1].min(i / w), b[2].max(i % w), b[3].max(i / w)];
        if seen[i] {
            continue;
        }
        let (mut next, mut size) = (vec![i], 0);
        seen[i] = true;
        while let Some(i) = next.pop() {
            size += 1;
            for j in [i - 1, i + 1, i - w, i + w, i - w - 1, i - w + 1, i + w - 1, i + w + 1] {
                if dark[j] >= 0.3 && !seen[j] {
                    seen[j] = true;
                    next.push(j);
                }
            }
        }
        pieces += usize::from(size > 6);
    }
    (b, dark.iter().sum(), pieces)
}

fn path(shape: PathShape) -> TextPath {
    TextPath { shape, ..TextPath::default() }
}

#[test]
fn bent_text_keeps_its_letters_and_joins() {
    let mut r = Renderer::new(".");
    let look = std::env::var_os("LOOK").map(std::path::PathBuf::from);
    let drawn = TextPath {
        points: vec![[300.0, 60.0], [120.0, -60.0], [-100.0, 60.0], [-300.0, -40.0]],
        ..path(PathShape::Drawn)
    };
    let ways = [
        ("arc", TextPath { bend: 150.0, ..path(PathShape::Arc) }),
        ("smile", TextPath { bend: -120.0, ..path(PathShape::Arc) }),
        ("circle", path(PathShape::Circle)),
        ("inside", TextPath { flip: true, ..path(PathShape::Circle) }),
        ("wave", TextPath { size: 80.0, ..path(PathShape::Wave) }),
        ("drawn", drawn),
    ];
    for font in FONTS {
        for words in ["مرحبا بكم في المحل", "Hello wide world"] {
            let flat = ink(&r.frame(&text(words, font, None, 0.0), 0.0, 1.0).unwrap());
            for (name, path) in &ways {
                let pix = r.frame(&text(words, font, Some(path.clone()), 0.0), 0.0, 1.0).unwrap();
                if let Some(d) = &look {
                    pix.save_png(d.join(format!("bend {name} {font} {}.png", words.len()))).unwrap();
                }
                let bent = ink(&pix);
                // A dot that nearly touches its letter may go either way.
                let same = bent.2.abs_diff(flat.2) <= 1;
                assert!(same, "{name} {font} {words}: {} pieces, not {}", bent.2, flat.2);
                let much = bent.1 / flat.1;
                assert!((0.85..1.2).contains(&much), "{name} {font} {words}: {much}");
            }
        }
    }
}

#[test]
fn a_line_is_followed_and_text_moves_along_it() {
    let mut r = Renderer::new(".");
    let mut seen =
        |path: TextPath, along: f32| ink(&r.frame(&text("OOOO", "Cairo", Some(path), along), 0.0, 1.0).unwrap()).0;
    // Without a bend it is where straight text is.
    let arc = |bend| TextPath { bend, ..path(PathShape::Arc) };
    let straight = seen(arc(0.0), 0.0);
    assert!(straight[2] - straight[0] > 120 && straight[3] - straight[1] < 60, "{straight:?}");
    assert!(seen(arc(180.0), 0.0)[3] - seen(arc(180.0), 0.0)[1] > 80);
    // On top of a circle of 400 pixels, then a quarter further on its right side, then below.
    let circle = || path(PathShape::Circle);
    let [top, right, below] = [0.0, 0.25, 0.5].map(|a| seen(circle(), a));
    assert!((50..100).contains(&top[1]) && (395..405).contains(&((top[0] + top[2]) / 2)), "{top:?}");
    assert!((600..660).contains(&right[2]) && right[1] > 200, "{right:?}");
    assert!((500..545).contains(&below[3]), "{below:?}");
    assert_eq!(seen(circle(), 1.0), top);
    // Inside along the bottom it is above the line.
    assert!(seen(TextPath { flip: true, ..circle() }, 0.0)[3] <= 505);
    // A line that was drawn from right to left is read from left to right all the same.
    let line = |a: f32, b: f32| TextPath { points: vec![[a, 100.0], [b, 100.0]], ..path(PathShape::Drawn) };
    assert_eq!(seen(line(-200.0, 200.0), 0.0), seen(line(200.0, -200.0), 0.0));
    let (here, on) = (seen(line(-200.0, 200.0), 0.0), seen(line(-200.0, 200.0), 0.25));
    assert!((98..=102).contains(&(on[0] - here[0])), "{here:?} {on:?}");
    // Refused, and too narrow for the letters without breaking.
    assert!(line(0.0, 1.0).check().is_ok() && path(PathShape::Drawn).check().is_err());
    seen(TextPath { size: 10.0, ..circle() }, 0.3);
    seen(line(0.0, 0.0), 0.0);
}
