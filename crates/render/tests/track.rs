//! Videos are made in which something moves along a known path, to compare what was found with it.
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use studio_render::track::{follow, Spot};

const W: usize = 640;
const H: usize = 360;
const FPS: f32 = 25.0;

/// Something uneven that is the same each time.
fn noise(x: i32, y: i32) -> f32 {
    let mut n = (x.wrapping_mul(374_761_393) ^ y.wrapping_mul(668_265_263)) as u32;
    n = (n ^ (n >> 13)).wrapping_mul(1_274_126_177);
    (n >> 24) as f32
}

fn smooth_noise(x: f32, y: f32) -> f32 {
    let (i, j) = (x.floor(), y.floor());
    let (fx, fy) = (x - i, y - j);
    let at = |a: f32, b: f32| noise((i + a) as i32, (j + b) as i32);
    let across = |b: f32| at(0.0, b) + (at(1.0, b) - at(0.0, b)) * fx;
    across(0.0) + (across(1.0) - across(0.0)) * fy
}

/// A video of a patterned disc over a pattern that slides, `place` giving its centre and radius in pixels,
/// or None when it is not there.
fn film(name: &str, seconds: f32, place: &dyn Fn(f32) -> Option<(f32, f32, f32)>) -> PathBuf {
    let out = std::env::temp_dir().join(format!("studio-track-{name}-{}.mp4", std::process::id()));
    let mut ffmpeg = std::process::Command::new("ffmpeg")
        .args(["-v", "error", "-y", "-f", "rawvideo", "-pix_fmt", "gray", "-s", &format!("{W}x{H}")])
        .args(["-r", &FPS.to_string(), "-i", "pipe:0", "-pix_fmt", "yuv420p", "-crf", "23"])
        .arg(&out)
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    let mut pipe = ffmpeg.stdin.take().unwrap();
    for n in 0..(seconds * FPS) as usize {
        let t = n as f32 / FPS;
        let disc = place(t);
        let mut frame = Vec::with_capacity(W * H);
        for i in 0..W * H {
            let (x, y) = ((i % W) as f32, (i / W) as f32);
            let mut v = 40.0 + smooth_noise(x / 23.0 + t * 0.6, y / 23.0) * 0.5;
            if let Some((cx, cy, r)) = disc {
                let (u, w) = ((x + 0.5 - cx) / r, (y + 0.5 - cy) / r);
                if u.hypot(w) < 1.0 {
                    v = 30.0 + smooth_noise(u * 3.0 + 50.0, w * 3.0 + 50.0) * 0.8;
                }
            }
            frame.push(v.clamp(0.0, 255.0) as u8);
        }
        pipe.write_all(&frame).unwrap();
    }
    drop(pipe);
    assert!(ffmpeg.wait().unwrap().success());
    out
}

fn area((x, y, r): (f32, f32, f32)) -> [f32; 4] {
    [(x - r) / W as f32, (y - r) / H as f32, 2.0 * r / W as f32, 2.0 * r / H as f32]
}

/// The largest distance from the true path, as a part of the picture's width, and the largest error in size.
fn worst(found: &[Spot], place: &dyn Fn(f32) -> Option<(f32, f32, f32)>, r0: f32) -> (f32, f32) {
    found.iter().fold((0.0, 0.0), |worst: (f32, f32), s| {
        // A frame that the reader shows is at most one frame away.
        let near = [-1.0, 0.0, 1.0].iter().filter_map(|k| place((s.t + k / FPS).max(0.0)));
        let miss = near.map(|(x, y, r)| {
            let far = (s.x * W as f32 - x).hypot(s.y * H as f32 - y) / W as f32;
            (far, (s.size * r0 / r - 1.0).abs())
        });
        let best = miss.min_by(|a, b| a.0.total_cmp(&b.0)).unwrap_or((1.0, 1.0));
        (worst.0.max(best.0), worst.1.max(best.1))
    })
}

#[test]
fn a_moving_thing_that_grows_is_followed_both_ways() {
    let place = |t: f32| {
        let (x, y) = (150.0 + 85.0 * t, 180.0 + 90.0 * (t * 1.7).sin());
        Some((x, y, 30.0 + 8.0 * t))
    };
    let file = film("grow", 4.0, &place);
    let mark = place(1.0).unwrap();
    let found = follow(&file, (0.0, 4.0), 1.0, area(mark), &mut |_| true).unwrap();
    let (first, last) = (found[0].t, found[found.len() - 1].t);
    let (far, size) = worst(&found, &place, mark.2);
    println!("{} places, {first} to {last}, off by {far} of the width, size by {size}", found.len());
    assert!(first < 0.1 && last > 3.8, "{first} {last}");
    assert!(far < 0.01 && size < 0.08, "{far} {size}");
    assert!(found.windows(2).all(|w| w[1].t > w[0].t));

    assert_eq!(follow(&file, (0.0, 4.0), 1.0, area(mark), &mut |p| p < 0.5).unwrap_err(), "cancelled");
    let small = follow(&file, (0.0, 4.0), 1.0, [0.5, 0.5, 0.001, 0.001], &mut |_| true).unwrap_err();
    assert!(small.contains("too small"), "{small}");
    let _ = std::fs::remove_file(file);
}

#[test]
fn what_goes_away_is_not_guessed() {
    // Gone for good after 2.4 seconds, and out of the picture in the other video.
    let gone = |t: f32| (t < 2.4).then_some((200.0 + 60.0 * t, 180.0, 36.0));
    let leaves = |t: f32| Some((360.0 + 120.0 * t, 200.0, 36.0));
    let last = |name: &str, place: &dyn Fn(f32) -> Option<(f32, f32, f32)>, at: f32| {
        let file: &Path = &film(name, 4.0, place);
        let found = follow(file, (0.0, 4.0), at, area(place(at).unwrap()), &mut |_| true).unwrap();
        let _ = std::fs::remove_file(file);
        let (far, _) = worst(&found, place, 36.0);
        println!("{name}: last seen at {}, off by {far}", found[found.len() - 1].t);
        assert!(far < 0.02, "{name}: {far}");
        found[found.len() - 1].t
    };
    let seen = last("gone", &gone, 0.5);
    assert!((2.2..2.5).contains(&seen), "{seen}");
    // Its middle reaches the edge at 2.33 seconds.
    let seen = last("leaves", &leaves, 0.2);
    assert!((1.9..2.5).contains(&seen), "{seen}");
}

#[test]
fn a_moment_behind_something_does_not_lose_it() {
    let place = |t: f32| Some((150.0 + 80.0 * t, 180.0, 34.0));
    let seen = |t: f32| place(t).filter(|_| !(1.4..1.55).contains(&t));
    let file = film("hidden", 3.0, &seen);
    let found = follow(&file, (0.0, 3.0), 0.5, area(place(0.5).unwrap()), &mut |_| true).unwrap();
    let _ = std::fs::remove_file(file);
    let (far, _) = worst(&found, &place, 34.0);
    assert!(found[found.len() - 1].t > 2.8 && far < 0.02, "{} {far}", found[found.len() - 1].t);
}
