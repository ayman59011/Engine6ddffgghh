//! What is heard, measured in the mix that playback and export share.
use std::io::Read;
use std::process::Stdio;
use studio_core::*;

fn dir(name: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("studio-s-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn sound(dir: &std::path::Path, name: &str, graph: &str) -> Content {
    let ok = std::process::Command::new("ffmpeg")
        .args(["-v", "error", "-y", "-f", "lavfi", "-i", graph])
        .arg(dir.join(name))
        .status()
        .unwrap()
        .success();
    assert!(ok);
    Content::Audio { path: name.into(), offset: 0.0, volume: 1.0 }
}

const RATE: u32 = 16000;

fn mix(p: &Project, dir: &std::path::Path) -> Vec<f32> {
    let mut child =
        studio_render::audio::playback(p, dir, 0.0, RATE).unwrap().unwrap().stdout(Stdio::piped()).spawn().unwrap();
    let mut data = Vec::new();
    child.stdout.take().unwrap().read_to_end(&mut data).unwrap();
    child.wait().unwrap();
    data.chunks(4).map(|b| i16::from_le_bytes([b[0], b[1]]) as f32 / 32768.0).collect()
}

/// Strength of one tone between two moments.
fn tone(s: &[f32], hz: f32, from: f32, to: f32) -> f32 {
    let part = &s[(from * RATE as f32) as usize..(to * RATE as f32) as usize];
    let (mut a, mut b) = (0.0, 0.0);
    for (i, v) in part.iter().enumerate() {
        let (sin, cos) = (i as f32 * hz * std::f32::consts::TAU / RATE as f32).sin_cos();
        (a, b) = (a + v * sin, b + v * cos);
    }
    (a * a + b * b).sqrt() * 2.0 / part.len() as f32
}

fn loud(s: &[f32], from: f32, to: f32) -> f32 {
    let part = &s[(from * RATE as f32) as usize..(to * RATE as f32) as usize];
    (part.iter().map(|v| v * v).sum::<f32>() / part.len() as f32).sqrt()
}

#[test]
fn music_goes_down_under_speech_and_comes_back() {
    let d = dir("duck");
    let mut p = Project { duration: 7.0, ..Project::default() };
    let layer = |content, start, end| LayerSpec { content, start: Some(start), end: Some(end), ..Default::default() };
    let music = sound(&d, "music.wav", "sine=440:d=7,volume=2");
    let speech = sound(&d, "speech.wav", "sine=1500:d=2,volume=2");
    let music = apply(&mut p, Command::AddLayer { layer: layer(music, 0.0, 7.0) }).unwrap().unwrap();
    apply(&mut p, Command::AddLayer { layer: layer(speech, 2.0, 4.0) }).unwrap();
    let plain = mix(&p, &d);
    apply(&mut p, Command::SetSound { id: music, denoise: None, duck: Some(0.7) }).unwrap();
    let low = mix(&p, &d);
    assert!((low.len() as f32 / RATE as f32 - 7.0).abs() < 0.1, "{}", low.len());
    let music = |s: &[f32], t| tone(s, 440.0, t, t + 1.0);
    assert!((music(&low, 0.5) / music(&plain, 0.5) - 1.0).abs() < 0.05);
    let under = music(&low, 2.6) / music(&plain, 2.6);
    assert!((0.03..0.4).contains(&under), "{under}");
    assert!((music(&low, 5.8) / music(&plain, 5.8) - 1.0).abs() < 0.1);
    // The speech itself stays as it was.
    assert!((tone(&low, 1500.0, 2.5, 3.5) / tone(&plain, 1500.0, 2.5, 3.5) - 1.0).abs() < 0.05);
    std::fs::remove_dir_all(d).unwrap();
}

#[test]
fn steady_noise_is_taken_out() {
    let d = dir("noise");
    let noisy = "anoisesrc=d=6:c=pink:a=0.06:seed=1[n];sine=600:d=6,volume='2*between(mod(t,2),1,1.8)':eval=frame[s];[n][s]amix=normalize=0";
    let noisy = sound(&d, "noisy.wav", noisy);
    let mut p = Project { duration: 6.0, ..Project::default() };
    let layer = LayerSpec { content: noisy, ..Default::default() };
    let id = apply(&mut p, Command::AddLayer { layer }).unwrap().unwrap();
    let before = mix(&p, &d);
    apply(&mut p, Command::SetSound { id, denoise: Some(0.6), duck: None }).unwrap();
    let after = mix(&p, &d);
    let quiet = loud(&after, 4.2, 4.8) / loud(&before, 4.2, 4.8);
    let speech = tone(&after, 600.0, 5.1, 5.7) / tone(&before, 600.0, 5.1, 5.7);
    println!("noise left {quiet}, sound kept {speech}");
    assert!(quiet < 0.35 && speech > 0.85, "noise left {quiet}, sound kept {speech}");
    std::fs::remove_dir_all(d).unwrap();
}

#[test]
fn sound_stays_with_the_picture_when_the_speed_changes() {
    let d = dir("pace");
    // A short beep at every second of the file.
    let beeps = sound(&d, "beeps.wav", "sine=1000:d=10,volume='4*lt(mod(t,1),0.1)':eval=frame:enable=1");
    for reverse in [false, true] {
        let mut p = Project { duration: 40.0, ..Project::default() };
        let layer = LayerSpec { content: beeps.clone(), start: Some(0.5), end: Some(10.5), ..Default::default() };
        let id = apply(&mut p, Command::AddLayer { layer }).unwrap().unwrap();
        let flags = Flags { reverse: Some(reverse), ..Flags::default() };
        apply(&mut p, Command::SetFlags { id, flags }).unwrap();
        let points = [(2.5, 1.0), (3.5, 0.3), (5.5, 0.3), (6.5, 3.0)].map(|(at, speed)| Pace { at, speed }).to_vec();
        apply(&mut p, Command::SetPace { id, points }).unwrap();
        let l = p.layers[0].clone();
        p.duration = l.end;
        let heard = mix(&p, &d);
        assert!((heard.len() as f32 / RATE as f32 - l.end).abs() < 0.1);
        for second in 1..9 {
            // The middle of the beep, on the timeline.
            let at = second as f32 + 0.05;
            let t = if reverse { l.end - l.lasts(0.0, at) } else { l.start + l.lasts(0.0, at) };
            let window = |t: f32| tone(&heard, 1000.0, t - 0.01, t + 0.01);
            assert!(window(t) > 0.1, "no beep for second {second} at {t}, reverse {reverse}: {}", window(t));
            let quiet = if reverse { l.end - l.lasts(0.0, at + 0.5) } else { l.start + l.lasts(0.0, at + 0.5) };
            assert!(window(quiet) < 0.05, "a sound at {quiet}: {}", window(quiet));
        }
    }
    std::fs::remove_dir_all(d).unwrap();
}
