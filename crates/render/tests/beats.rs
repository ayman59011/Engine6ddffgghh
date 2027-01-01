//! Music of a known speed is made here, so the beats that are found can be measured.
use std::f32::consts::TAU;
use std::path::{Path, PathBuf};
use studio_render::beats;

const RATE: f32 = 22050.0;

fn wav(dir: &Path, name: &str, seconds: f32, sound: impl Fn(f32) -> f32) -> PathBuf {
    let data: Vec<u8> = (0..(seconds * RATE) as usize)
        .flat_map(|i| ((sound(i as f32 / RATE).clamp(-1.0, 1.0) * 30000.0) as i16).to_le_bytes())
        .collect();
    let mut file = b"RIFF".to_vec();
    file.extend((36 + data.len() as u32).to_le_bytes());
    file.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
    file.extend((RATE as u32).to_le_bytes());
    file.extend((RATE as u32 * 2).to_le_bytes());
    file.extend(b"\x02\0\x10\0data");
    file.extend((data.len() as u32).to_le_bytes());
    file.extend(data);
    let path = dir.join(name);
    std::fs::write(&path, file).unwrap();
    path
}

/// Noise that is the same each time.
fn noise(t: f32) -> f32 {
    let mut x = (t * RATE) as u32 ^ 0x9e37_79b9;
    for _ in 0..3 {
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
    }
    x as f32 / u32::MAX as f32 * 2.0 - 1.0
}

/// A drum on each beat, a snare on every second, hats between, and chords that change on every fourth.
fn song(t: f32, period: f32, from: f32) -> f32 {
    let t = t - from;
    if t < 0.0 {
        return 0.0;
    }
    let beat = (t / period) as u32;
    let since = t % period;
    let half = t % (period / 2.0);
    let kick = (TAU * 55.0 * since).sin() * (-since * 18.0).exp() * 0.5;
    let snare = if beat % 2 == 1 { noise(t) * (-since * 25.0).exp() * 0.25 } else { 0.0 };
    let hat = noise(t + 9.0) * (-half * 60.0).exp() * 0.12;
    let note = [220.0, 174.6, 261.6, 196.0][(beat / 4 % 4) as usize];
    let chord = [1.0, 1.26, 1.5].iter().map(|k| (TAU * note * k * t).sin()).sum::<f32>() * 0.06;
    kick + snare + hat + chord
}

#[test]
fn beats_are_found_at_every_speed_and_only_in_music() {
    let d = std::env::temp_dir().join(format!("studio-beats-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    for (speed, from) in [(75.0, 0.0), (90.0, 0.37), (120.0, 1.2), (128.0, 0.1), (140.0, 0.0), (165.0, 0.5)] {
        let period = 60.0 / speed;
        let found = beats::find(&wav(&d, "song.wav", 24.0, |t| song(t, period, from))).unwrap();
        // Slow music may be counted twice as fast, on the hats between its beats.
        let gap = (found[found.len() - 1] - found[0]) / (found.len() - 1) as f32;
        let period = if speed < 80.0 && gap < period * 0.75 { period / 2.0 } else { period };
        let off = |b: &f32| ((b - from) / period - ((b - from) / period).round()).abs() * period;
        let worst = found.iter().map(off).fold(0.0, f32::max);
        assert!(worst < 0.05, "{speed}: {worst}");
        let expected = (24.0 - from) / period;
        assert!((found.len() as f32 - expected).abs() < 3.0, "{speed}: {} beats, not {expected}", found.len());
    }
    let quiet = beats::find(&wav(&d, "quiet.wav", 12.0, |t| song(t, 0.5, 0.0) * 0.03)).unwrap();
    assert!(quiet.len() > 20);
    let tone = wav(&d, "tone.wav", 12.0, |t| (t * 1400.0).sin() * 0.4);
    let hiss = wav(&d, "hiss.wav", 12.0, |t| noise(t) * 0.3);
    let silence = wav(&d, "silence.wav", 12.0, |_| 0.0);
    let short = wav(&d, "short.wav", 0.1, |_| 0.0);
    for file in [tone, hiss, silence, short] {
        assert_eq!(beats::find(&file).unwrap_err(), "no clear beat", "{}", file.display());
    }
    let _ = std::fs::remove_dir_all(d);
}
