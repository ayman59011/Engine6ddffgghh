//! Real pictures made small and enlarged again.
use image::imageops::{resize, FilterType};
use image::{Rgb, RgbImage, Rgba, RgbaImage};
use std::path::PathBuf;
use std::process::Command as Run;
use studio_render::enlarge::{self, Way};

fn plain(by: u32) -> Way {
    Way { by, clean: false }
}

fn folder(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("studio-enlarge-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// The mean difference of two pictures, and how much detail the first has against the second.
fn compare(a: &RgbImage, b: &RgbImage) -> (f32, f32) {
    let off = a.as_raw().iter().zip(b.as_raw()).map(|(a, b)| a.abs_diff(*b) as f32).map(|d| d * d).sum::<f32>();
    let detail = |p: &RgbImage| {
        let step = |x: u32, y: u32| p.get_pixel(x, y)[1].abs_diff(p.get_pixel(x - 1, y)[1]) as f32;
        (1..p.width()).flat_map(|x| (0..p.height()).map(move |y| (x, y))).map(|(x, y)| step(x, y)).sum::<f32>()
    };
    ((off / a.as_raw().len() as f32).sqrt(), detail(a) / detail(b))
}

#[test]
fn a_photo_gets_its_detail_back() {
    let d = folder("photo");
    let whole = image::open(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/astronaut.jpg")).unwrap().to_rgb8();
    let (w, h) = (whole.width() / 4 * 4, whole.height() / 4 * 4);
    let whole = image::imageops::crop_imm(&whole, 0, 0, w, h).to_image();
    for by in [2, 4] {
        let small = resize(&whole, w / by, h / by, FilterType::Lanczos3);
        small.save(d.join("small.png")).unwrap();
        let out = d.join(format!("large{by}.png"));
        let mut told = Vec::new();
        enlarge::picture(&d.join("small.png"), plain(by), &out, &mut |p| {
            told.push(p);
            true
        })
        .unwrap();
        let large = image::open(&out).unwrap().to_rgb8();
        assert_eq!(large.dimensions(), (w, h));
        let simple = resize(&small, w, h, FilterType::CatmullRom);
        let ((off, detail), (plain_off, plain_detail)) = (compare(&large, &whole), compare(&simple, &whole));
        println!("x{by}: off {off:.2} against {plain_off:.2}, detail {detail:.2} against {plain_detail:.2}");
        assert!(detail > plain_detail * 1.1, "no clearer: {detail} against {plain_detail}");
        assert!(off < plain_off, "further from the original: {off} against {plain_off}");
        // Strong compression leaves marks, which are taken away on request.
        if by == 4 {
            let mut data = Vec::new();
            image::codecs::jpeg::JpegEncoder::new_with_quality(&mut data, 30).encode_image(&small).unwrap();
            std::fs::write(d.join("poor.jpg"), data).unwrap();
            let run = |clean: bool| {
                enlarge::picture(&d.join("poor.jpg"), Way { by, clean }, &out, &mut |_| true).unwrap();
                // A plain part of the background, where nothing should be seen.
                let sky = image::imageops::crop_imm(&image::open(&out).unwrap().to_rgb8(), 330, 30, 60, 60).to_image();
                let even = image::imageops::blur(&sky, 6.0);
                compare(&sky, &even).0
            };
            let (left, cleaned) = (run(false), run(true));
            println!("marks {left:.2}, cleaned {cleaned:.2}");
            assert!(cleaned < left);
        }
        // Made small again it is what it was.
        let back = resize(&large, w / by, h / by, FilterType::Triangle);
        assert!(compare(&back, &small).0 < 7.0);
    }
    let _ = std::fs::remove_dir_all(d);
}

#[test]
fn no_lines_show_where_the_squares_meet() {
    let d = folder("lines");
    // Larger than one square, with a soft slope that would show any step.
    let slope = RgbImage::from_fn(460, 340, |x, y| Rgb([(40 + x / 3) as u8, (60 + y / 3) as u8, 90]));
    slope.save(d.join("a.png")).unwrap();
    enlarge::picture(&d.join("a.png"), plain(2), &d.join("b.png"), &mut |_| true).unwrap();
    let large = image::open(d.join("b.png")).unwrap().to_rgb8();
    for (x, y, p) in large.enumerate_pixels() {
        let want = [40.0 + x as f32 / 6.0, 60.0 + y as f32 / 6.0, 90.0];
        let off = (0..3).map(|c| (p[c] as f32 - want[c]).abs()).fold(0.0, f32::max);
        assert!(off < 5.0, "{off} at {x}, {y}");
    }
    let middle = 460;
    let row = |x: u32| (0..680).map(|y| large.get_pixel(x, y)[0] as f32).sum::<f32>() / 680.0;
    assert!((row(middle) - row(middle - 1)).abs() < 1.0, "a step at the edge of a square");

    // The same part of a photo, with and without an edge of a square in its middle.
    let whole = image::open(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/astronaut.jpg")).unwrap().to_rgb8();
    let part = |x: u32, w: u32, name: &str| {
        image::imageops::crop_imm(&whole, x, 0, w, 200).to_image().save(d.join("p.png")).unwrap();
        enlarge::picture(&d.join("p.png"), plain(2), &d.join(name), &mut |_| true).unwrap();
        image::open(d.join(name)).unwrap().to_rgb8()
    };
    let (long, short) = (part(0, 512, "long.png"), part(130, 250, "short.png"));
    let cut = |p: &RgbImage, x: u32| image::imageops::crop_imm(p, x, 0, 200, 400).to_image();
    assert!(compare(&cut(&long, 412), &cut(&short, 152)).0 < 1.0);

    let d2 = d.join("b2.png");
    assert_eq!(enlarge::picture(&d.join("a.png"), plain(2), &d2, &mut |_| false).unwrap_err(), "cancelled");
    assert!(!d2.exists());
    assert!(!enlarge::fits(4000, 3000, 4, false) && enlarge::fits(4000, 3000, 2, false));
    let _ = std::fs::remove_dir_all(d);
}

#[test]
fn what_is_clear_stays_clear() {
    let d = folder("clear");
    let round = RgbaImage::from_fn(60, 60, |x, y| {
        let inside = (x as f32 - 29.5).hypot(y as f32 - 29.5) < 20.0;
        if inside {
            Rgba([240, 200, 40, 255])
        } else {
            Rgba([0, 0, 0, 0])
        }
    });
    round.save(d.join("a.png")).unwrap();
    enlarge::picture(&d.join("a.png"), plain(4), &d.join("b.png"), &mut |_| true).unwrap();
    let large = image::open(d.join("b.png")).unwrap().to_rgba8();
    assert_eq!(large.dimensions(), (240, 240));
    assert_eq!((large.get_pixel(4, 4)[3], large.get_pixel(120, 120)[3]), (0, 255));
    // No dark line around it.
    for p in large.pixels().filter(|p| p[3] > 30) {
        assert!(p[0] > 200 && p[1] > 160, "{p:?}");
    }
    let _ = std::fs::remove_dir_all(d);
}

#[test]
fn a_video_keeps_its_length_sound_and_colours() {
    let d = folder("video");
    let file = d.join("a.mp4");
    let made = Run::new("ffmpeg")
        .args(["-v", "error", "-y", "-f", "lavfi", "-i", "testsrc=s=96x64:r=10:d=1", "-f", "lavfi"])
        .args(["-i", "sine=d=1", "-pix_fmt", "yuv420p", "-c:v", "libx264", "-c:a", "aac"])
        .arg(&file)
        .status();
    if !made.is_ok_and(|s| s.success()) {
        return eprintln!("no ffmpeg");
    }
    let out = d.join("b.mp4");
    enlarge::video(&file, (0.0, 1.0), plain(2), &out, &mut |_| true).unwrap();
    let info = studio_render::media::probe(&out).unwrap();
    assert_eq!((info.width, info.height), (192, 128));
    assert!((info.duration - 1.0).abs() < 0.15, "{}", info.duration);
    let mean = |f: &std::path::Path| {
        let p = studio_render::media::thumbnail(f, 0.5, 64).unwrap();
        let n = p.pixels().len() as f32;
        let sum = p
            .pixels()
            .iter()
            .fold([0.0; 3], |s, p| [s[0] + p.red() as f32, s[1] + p.green() as f32, s[2] + p.blue() as f32]);
        sum.map(|s| s / n)
    };
    let (a, b) = (mean(&file), mean(&out));
    assert!((0..3).all(|c| (a[c] - b[c]).abs() < 5.0), "{a:?} {b:?}");
    let other = d.join("c.mp4");
    assert_eq!(enlarge::video(&file, (0.0, 1.0), plain(2), &other, &mut |_| false).unwrap_err(), "cancelled");
    assert!(!other.exists() && std::fs::read_dir(&d).unwrap().count() == 2);
    let _ = std::fs::remove_dir_all(d);
}
