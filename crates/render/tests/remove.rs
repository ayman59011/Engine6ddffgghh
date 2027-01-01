//! Something is put on a known background and removed again, so that the result can be compared with it.
use std::path::{Path, PathBuf};
use studio_core::Wipe;
use studio_render::remove::{self, Mark};

fn ffmpeg(args: &[&str], out: &Path) {
    let run = std::process::Command::new("ffmpeg").args(["-v", "error", "-y"]).args(args).arg(out).status().unwrap();
    assert!(run.success());
}

const W: usize = 480;
const H: usize = 320;

/// Brightness of each frame.
fn frames(file: &Path) -> Vec<Vec<u8>> {
    let out = std::process::Command::new("ffmpeg")
        .args(["-v", "error", "-i"])
        .arg(file)
        .args(["-pix_fmt", "gray", "-f", "rawvideo", "-"])
        .output()
        .unwrap()
        .stdout;
    out.chunks(W * H).map(<[u8]>::to_vec).collect()
}

/// The mean difference inside a box, and the largest anywhere, over blocks of 8 pixels.
fn off(a: &[u8], b: &[u8]) -> f32 {
    let block = |i: usize| {
        let (x, y) = (i % (W / 8) * 8, i / (W / 8) * 8);
        let one = |k: usize| a[(y + k / 8) * W + x + k % 8].abs_diff(b[(y + k / 8) * W + x + k % 8]) as f32;
        (0..64).map(one).sum::<f32>() / 64.0
    };
    (0..W * H / 64).map(block).fold(0.0, f32::max)
}

fn folder(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("studio {name}'s {}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// A still scene with detail, and what is laid over it.
const SCENE: &str = "mandelbrot=s=480x320:r=25:start_scale=0.9:end_scale=0.9:end_pts=99999999";

fn around(x: f32, y: f32, w: f32, h: f32) -> Mark {
    let (x0, y0, x1, y1) = (x / W as f32, y / H as f32, (x + w) / W as f32, (y + h) / H as f32);
    Mark { loops: vec![vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1]]], strokes: Vec::new() }
}

#[test]
fn what_passes_by_leaves_no_trace() {
    let d = folder("passing");
    let (clean, with, out) = (d.join("clean.mp4"), d.join("with رحلة.mp4"), d.join("edited").join("without.mp4"));
    // A striped box crosses the picture, and a small one moves elsewhere and stays.
    let passing =
        "[1]format=rgba[b];[2]format=rgba[s];[0][b]overlay=x='40+70*t':y=120[o];[o][s]overlay=x='200+20*t':y=20";
    let (long, sound) = (["-t", "4", "-crf", "12"], ["-f", "lavfi", "-i", "sine=d=4"]);
    ffmpeg(&[&["-f", "lavfi", "-i", SCENE][..], &long].concat(), &clean);
    let boxes = ["-f", "lavfi", "-i", "testsrc=s=60x80:r=25", "-f", "lavfi", "-i", "color=white:s=24x24:r=25"];
    let all = [&["-f", "lavfi", "-i", SCENE][..], &boxes, &sound, &["-filter_complex", passing], &long].concat();
    ffmpeg(&all, &with);
    let mut told = Vec::new();
    let mut tell = |p| {
        told.push(p);
        true
    };
    // At second 2 it is at 180.
    remove::video(&with, (0.0, 4.0), 2.0, &around(177.0, 117.0, 66.0, 86.0), &out, &mut tell).unwrap();
    assert!(told.windows(2).all(|w| w[1] >= w[0]) && *told.last().unwrap() > 0.9, "{told:?}");
    let info = studio_render::media::probe(&out).unwrap();
    assert!(info.has_audio && (info.duration - 4.0).abs() < 0.1 && info.width as usize == W);
    let (clean, out_) = (frames(&clean), frames(&out));
    assert!(out_.len().abs_diff(clean.len()) <= 1, "{} {}", out_.len(), clean.len());
    let mut small = 0;
    for (i, (a, b)) in clean.iter().zip(&out_).enumerate() {
        // The other one is still there, in the upper part.
        let lower = |f: &[u8]| {
            let mut f = f.to_vec();
            f[..W * 72].fill(0);
            f
        };
        let worst = off(&lower(a), &lower(b));
        assert!(worst < 14.0, "frame {i}: {worst}");
        small += (off(a, b) > 20.0) as usize;
    }
    assert!(small > 90, "the small one was removed too: {small}");

    let stopped = d.join("stopped.mp4");
    let mark = around(177.0, 117.0, 66.0, 86.0);
    assert_eq!(remove::video(&with, (0.0, 4.0), 2.0, &mark, &stopped, &mut |_| false).unwrap_err(), "cancelled");
    assert!(!stopped.exists() && !d.join("stopped.part.mp4").exists());
    // On Windows a stopped ffmpeg can hold its file for a moment longer.
    let _ = std::fs::remove_dir_all(d);
}

#[test]
fn what_never_moves_is_filled_without_flicker() {
    let d = folder("staying");
    let (with, out) = (d.join("with.mp4"), d.join("without.mp4"));
    let scene =
        "gradients=s=480x320:r=25:c0=0x3060a0:c1=0x90b0e0:x0=0:y0=0:x1=0:y1=320:speed=0.00001,format=yuv420p,noise=alls=6:allf=t";
    let logo = "[1]format=rgba[b];[0][b]overlay=x=300:y=40";
    let box_ = ["-f", "lavfi", "-i", "testsrc=s=100x50:r=25", "-filter_complex", logo, "-t", "3"];
    ffmpeg(&[&["-f", "lavfi", "-i", scene][..], &box_].concat(), &with);
    remove::video(&with, (0.0, 3.0), 1.0, &around(297.0, 37.0, 106.0, 56.0), &out, &mut |_| true).unwrap();
    let all = frames(&out);
    let mean =
        |f: &[u8], x: usize, y: usize| (0..400).map(|i| f[(y + i / 20) * W + x + i % 20] as f32).sum::<f32>() / 400.0;
    let first = mean(&all[0], 340, 55);
    for f in &all {
        // As bright as beside it, and the same all the time.
        assert!((mean(f, 340, 55) - mean(f, 200, 55)).abs() < 4.0 && (mean(f, 340, 55) - first).abs() < 2.0);
    }
    // On Windows a stopped ffmpeg can hold its file for a moment longer.
    let _ = std::fs::remove_dir_all(d);
}

#[test]
fn a_moving_camera_is_refused() {
    let d = folder("moving");
    let (with, out) = (d.join("with.mp4"), d.join("without.mp4"));
    let pan = "crop=480:320:x='40+12*t':y=40";
    ffmpeg(&["-f", "lavfi", "-i", &SCENE.replace("480x320", "640x420"), "-vf", pan, "-t", "4"], &with);
    let e = remove::video(&with, (0.0, 4.0), 2.0, &around(177.0, 117.0, 66.0, 86.0), &out, &mut |_| true).unwrap_err();
    assert!(e.contains("camera moves"), "{e}");
    assert!(!out.exists());
    // On Windows a stopped ffmpeg can hold its file for a moment longer.
    let _ = std::fs::remove_dir_all(d);
}

#[test]
fn a_thing_goes_from_a_picture() {
    let d = folder("picture");
    let (file, out) = (d.join("a.png"), d.join("edited").join("b.png"));
    let wall = |x: u32, y: u32| {
        let brick = (y % 12 < 2) || ((x + y / 12 * 9) % 30 < 2);
        if brick {
            [200, 195, 190, 255]
        } else {
            [150, 70, 50, 255]
        }
    };
    let mut pic = image::RgbaImage::from_fn(300, 200, |x, y| image::Rgba(wall(x, y)));
    for (x, y) in (130..170).flat_map(|x| (80..120).map(move |y| (x, y))) {
        pic.put_pixel(x, y, image::Rgba([20, 220, 40, 255]));
    }
    pic.save(&file).unwrap();
    // Brushed over, in one thick line.
    let stroke = Wipe { points: vec![[0.45, 0.5], [0.55, 0.5]], width: 48.0 / 300.0, soft: 0.0, restore: false };
    remove::picture(&file, &Mark { strokes: vec![stroke], loops: Vec::new() }, &out, &mut |_| true).unwrap();
    let made = image::open(&out).unwrap().to_rgba8();
    let green = made.pixels().filter(|p| p.0[1] as i32 > p.0[0] as i32 + 20).count();
    assert_eq!(green, 0);
    // Far from it nothing changed, and where it was there are bricks again.
    assert!((0..300).all(|x| made.get_pixel(x, 30).0 == wall(x, 30)));
    let inside = (130..170).flat_map(|x| (80..120).map(move |y| (x, y)));
    let wrong = inside.filter(|(x, y)| made.get_pixel(*x, *y).0[0].abs_diff(wall(*x, *y)[0]) > 25).count();
    println!("{wrong} of 1600 differ");
    assert!(wrong < 400, "{wrong}");
    assert!(remove::picture(&file, &Mark::default(), &out, &mut |_| true).is_err());
    // On Windows a stopped ffmpeg can hold its file for a moment longer.
    let _ = std::fs::remove_dir_all(d);
}
