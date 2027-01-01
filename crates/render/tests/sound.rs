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

#[test]
fn the_tone_of_a_sound_can_be_changed() {
    let d = dir("tone");
    let both = "sine=80:d=4[a];sine=9000:d=4[b];sine=1200:d=4[c];[a][b][c]amix=inputs=3:normalize=0";
    let content = sound(&d, "three.wav", both);
    let mut p = Project { duration: 4.0, ..Project::default() };
    let id = apply(&mut p, Command::AddLayer { layer: LayerSpec { content, ..Default::default() } }).unwrap().unwrap();
    let before = mix(&p, &d);
    let mut with = |tone: Tone| {
        apply(&mut p, Command::SetTone { id, tone }).unwrap();
        mix(&p, &d)
    };
    let of = |s: &[f32], hz| tone(s, hz, 1.0, 3.0);
    // RATE hears nothing above 8 kHz, so the treble is measured with the middle left alone.
    let low = with(Tone { bass: -12.0, ..Tone::default() });
    assert!(of(&low, 80.0) < 0.5 * of(&before, 80.0) && of(&low, 1200.0) > 0.9 * of(&before, 1200.0));
    let middle = with(Tone { middle: 6.0, ..Tone::default() });
    assert!(of(&middle, 1200.0) > 1.7 * of(&before, 1200.0));
    let phone = with(Tone { voice: Voice::Phone, ..Tone::default() });
    assert!(of(&phone, 80.0) < 0.1 * of(&before, 80.0) && of(&phone, 1200.0) > 0.7 * of(&before, 1200.0));
    let high = with(Tone { pitch: 12.0, ..Tone::default() });
    assert_eq!(high.len(), before.len());
    assert!(of(&high, 2400.0) > 0.5 * of(&before, 1200.0) && of(&high, 1200.0) < 0.1 * of(&before, 1200.0));
    let robot = with(Tone { voice: Voice::Robot, ..Tone::default() });
    assert!(loud(&robot, 1.0, 3.0) > 0.01);
    assert!(apply(&mut p, Command::SetTone { id, tone: Tone { pitch: 30.0, ..Tone::default() } }).is_err());
    std::fs::remove_dir_all(d).unwrap();
}

#[test]
fn echo_and_rooms_go_on_after_the_sound() {
    let d = dir("echo");
    let content = sound(&d, "beep.wav", "sine=900:d=0.1,volume=4");
    let mut p = Project { duration: 3.0, ..Project::default() };
    let layer = LayerSpec { content, start: Some(0.5), end: Some(0.6), ..Default::default() };
    let id = apply(&mut p, Command::AddLayer { layer }).unwrap().unwrap();
    let mut with = |tone: Tone| {
        apply(&mut p, Command::SetTone { id, tone }).unwrap();
        mix(&p, &d)
    };
    let echo = with(Tone { echo: 0.8, echo_every: 0.5, ..Tone::default() });
    let at = |t| loud(&echo, t, t + 0.1);
    assert!(
        at(1.0) > 0.3 * at(0.5) && at(1.5) < at(1.0) && at(1.5) > 0.1 * at(0.5),
        "{} {} {}",
        at(0.5),
        at(1.0),
        at(1.5)
    );
    assert!(at(0.75) < 0.01);
    let room = with(Tone { room: 0.8, ..Tone::default() });
    let at = |t| loud(&room, t, t + 0.1);
    println!("room {} {} {} {}", at(0.5), at(0.65), at(0.85), at(1.3));
    assert!(at(0.65) > 0.08 * at(0.5) && at(0.85) < at(0.65) && at(1.9) < 0.01 * at(0.5));
    std::fs::remove_dir_all(d).unwrap();
}

#[test]
fn quiet_and_loud_speech_become_more_alike() {
    let d = dir("even");
    let content = sound(&d, "talk.wav", "sine=500:d=4,volume='if(lt(t,2),6,0.8)':eval=frame");
    let mut p = Project { duration: 4.0, ..Project::default() };
    let id = apply(&mut p, Command::AddLayer { layer: LayerSpec { content, ..Default::default() } }).unwrap().unwrap();
    let ratio = |s: &[f32]| loud(s, 0.5, 1.8) / loud(s, 2.5, 3.8);
    let before = mix(&p, &d);
    apply(&mut p, Command::SetTone { id, tone: Tone { even: 0.7, ..Tone::default() } }).unwrap();
    let after = mix(&p, &d);
    assert!(ratio(&after) < 0.6 * ratio(&before), "{} {}", ratio(&before), ratio(&after));
    assert!(loud(&after, 2.5, 3.8) > loud(&before, 2.5, 3.8));
    assert!(after.iter().all(|v| v.abs() < 0.999));
    std::fs::remove_dir_all(d).unwrap();
}
