//! A shaking picture is made from a still one, so the shake that is left can be measured.
use std::path::Path;
use studio_render::steady;

fn ffmpeg(args: &[&str], out: &Path) {
    let run = std::process::Command::new("ffmpeg").args(["-v", "error", "-y"]).args(args).arg(out).status().unwrap();
    assert!(run.success());
}

/// How much the middle of the picture changes from one frame to the next.
fn unrest(file: &Path) -> f32 {
    let out = std::process::Command::new("ffmpeg")
        .args(["-v", "error", "-i"])
        .arg(file)
        .args(["-vf", "crop=200:120", "-pix_fmt", "gray", "-f", "rawvideo", "-"])
        .output()
        .unwrap()
        .stdout;
    let frames: Vec<&[u8]> = out.chunks_exact(200 * 120).collect();
    assert!(frames.len() > 50, "{}", frames.len());
    let differ = |a: &[u8], b: &[u8]| a.iter().zip(b).map(|(x, y)| x.abs_diff(*y) as f32).sum::<f32>() / a.len() as f32;
    frames.windows(2).map(|w| differ(w[0], w[1])).sum::<f32>() / (frames.len() - 1) as f32
}

#[test]
fn shake_goes_and_the_time_stays() {
    // A space and a quote, as in a real folder.
    let d = std::env::temp_dir().join(format!("studio steady's {}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    let (shaky, out) = (d.join("shaky رحلة.mp4"), d.join("edited").join("steady.mp4"));
    let scene = "mandelbrot=s=480x320:r=25:end_scale=3:start_scale=3";
    let shake = "crop=400:240:40+12*sin(n*1.9)+9*sin(n*0.7):40+12*cos(n*2.3)+8*sin(n*1.1)";
    let sound = ["-f", "lavfi", "-i", "sine=d=4"];
    ffmpeg(&[&["-f", "lavfi", "-i", scene][..], &sound, &["-vf", shake, "-t", "4"]].concat(), &shaky);
    let mut told = Vec::new();
    let mut tell = |p| {
        told.push(p);
        true
    };
    steady::steady(&shaky, 0.5, 3.5, steady::USUAL, &out, &mut tell).unwrap();
    let info = studio_render::media::probe(&out).unwrap();
    assert!((info.duration - 3.0).abs() < 0.1 && info.has_audio && info.width == 400, "{}", info.duration);
    let (before, after) = (unrest(&shaky), unrest(&out));
    println!("unrest {before} -> {after}");
    assert!(after < before * 0.5, "{before} {after}");
    assert!(told.windows(2).all(|w| w[1] >= w[0]) && *told.last().unwrap() > 0.9, "{told:?}");

    let stopped = d.join("stopped.mp4");
    assert_eq!(steady::steady(&shaky, 0.0, 4.0, 10, &stopped, &mut |_| false).unwrap_err(), "cancelled");
    assert!(!stopped.exists());
    // Also once the new file is being written.
    assert_eq!(steady::steady(&shaky, 0.0, 4.0, 10, &stopped, &mut |p| p < 0.55).unwrap_err(), "cancelled");
    assert!(!stopped.exists() && !stopped.with_extension("part.mp4").exists());
    std::fs::remove_dir_all(d).unwrap();
}
