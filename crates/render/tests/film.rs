//! Every page in one video, read back with ffmpeg.
use studio_core::*;
use studio_render::{export_film, film_length, media, Film, Options, Turn};

fn colour(path: &std::path::Path, seconds: f32) -> [u8; 3] {
    let run = media::tool("ffmpeg")
        .args(["-v", "error", "-ss", &seconds.to_string(), "-i"])
        .arg(path)
        .args(["-frames:v", "1", "-vf", "scale=1:1:flags=area", "-f", "rawvideo", "-pix_fmt", "rgb24", "pipe:1"])
        .output()
        .unwrap();
    run.stdout[..3].try_into().unwrap()
}

/// Loudness of each tenth of a second.
fn loud(path: &std::path::Path) -> Vec<f32> {
    let args = ["-ac", "1", "-ar", "8000", "-f", "s16le", "pipe:1"];
    let run = media::tool("ffmpeg").args(["-v", "error", "-i"]).arg(path).args(args).output().unwrap();
    let all: Vec<f32> = run.stdout.chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]]) as f32).collect();
    all.chunks(800).map(|c| c.iter().fold(0.0, |t, v| f32::max(t, v.abs())) / 32768.0).collect()
}

#[test]
fn pages_follow_each_other_with_their_sound() {
    if !media::available() {
        return;
    }
    let d = std::env::temp_dir().join(format!("studio-film-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    let tone = ["-v", "error", "-y", "-f", "lavfi", "-i", "sine=f=440:d=3"];
    assert!(media::tool("ffmpeg").args(tone).arg(d.join("a.wav")).status().unwrap().success());

    let mut p =
        Project { width: 320, height: 180, fps: 10, duration: 9.0, background: "#c81e1e".into(), ..Project::default() };
    // The second has its own length, as it has a sound; it is opened last and taller than wide.
    apply(&mut p, Command::AddPage { name: None }).unwrap();
    (p.width, p.height, p.duration, p.background) = (180, 320, 1.5, "#1ec81e".into());
    let content = Content::Audio { path: "a.wav".into(), offset: 0.0, volume: 1.0 };
    let layer = LayerSpec { content, start: Some(0.5), end: Some(3.0), ..Default::default() };
    apply(&mut p, Command::AddLayer { layer }).unwrap();
    apply(&mut p, Command::AddPage { name: None }).unwrap();
    p.background = "#1e1ec8".into();

    // The same page on its own.
    let page = p.with_page(p.page_ids()[1]).unwrap();
    let out = d.join("one.mp4");
    studio_render::export(&page, &d, &out, Options::default(), &mut |_| true).unwrap();
    let alone = loud(&out);
    assert!((15..=17).contains(&alone.len()), "{alone:?}");
    assert!(alone[..4].iter().all(|v| *v < 0.02) && alone[7..14].iter().all(|v| *v > 0.05), "{alone:?}");

    for turn in [Turn::Cut, Turn::Fade, Turn::Slide] {
        let film = Film { turn, still: Some(2.0) };
        assert_eq!(film_length(&p, film), 5.5);
        let out = d.join(format!("{turn:?}.mp4"));
        export_film(&p, &d, &out, Options::default(), film, &mut |_| true).unwrap();
        let info = media::probe(&out).unwrap();
        assert_eq!((info.width, info.height), (320, 180));
        assert!((info.duration - 5.5).abs() < 0.15, "{}", info.duration);
        let near = |t: f32, want: [u8; 3]| {
            let got = colour(&out, t);
            assert!(got.iter().zip(want).all(|(a, b)| a.abs_diff(b) < 14), "{turn:?} at {t}: {got:?}");
        };
        near(1.0, [200, 30, 30]);
        near(3.2, [30, 200, 30]);
        near(5.0, [30, 30, 200]);
        let middle = colour(&out, 2.2);
        assert_eq!(middle[0] > 60, turn != Turn::Cut, "{turn:?}: {middle:?}");
        // From half a second into the second page to its end, and not after it.
        let loud = loud(&out);
        assert!(loud[..24].iter().chain(&loud[37..]).all(|v| *v < 0.02), "{loud:?}");
        assert!(loud[27..34].iter().all(|v| *v > 0.05), "{loud:?}");
    }
    assert_eq!(film_length(&p, Film { turn: Turn::Cut, still: None }), 12.0);

    let out = d.join("no.mp4");
    let stopped = export_film(&p, &d, &out, Options::default(), Film::default(), &mut |done| done < 0.5);
    assert_eq!(stopped.unwrap_err(), "cancelled");
    assert!(!std::fs::read_dir(&d).unwrap().any(|f| f.unwrap().file_name().to_string_lossy().starts_with("no")));
    let _ = std::fs::remove_dir_all(d);
}
