use studio_core::*;

fn store(name: &str) -> Store {
    let dir = std::env::temp_dir().join(format!("studio-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    Store::open(dir.join("p.json")).unwrap()
}

fn text(t: &str) -> Command {
    Command::AddLayer {
        layer: LayerSpec {
            content: Content::Text { text: t.into(), size: 40.0, color: "#ffffff".into(), font: String::new() },
            name: None,
            start: None,
            end: None,
            ..LayerSpec::default()
        },
    }
}

#[test]
fn keyframes_interpolate_and_clamp() {
    let mut t = Track::fixed(7.0);
    assert_eq!(t.at(1.0), 7.0);
    t.set_key(Key { t: 2.0, v: 10.0, ease: Ease::Linear });
    t.set_key(Key { t: 0.0, v: 0.0, ease: Ease::Linear });
    assert_eq!((t.at(-1.0), t.at(1.0), t.at(9.0)), (0.0, 5.0, 10.0));
}

#[test]
fn a_batch_is_all_or_nothing_and_undoable() {
    let s = store("batch");
    assert!(s.edit(vec![text("a"), Command::RemoveLayer { id: 99 }]).is_err());
    assert!(s.load().unwrap().layers.is_empty());
    let (p, ids) = s.edit(vec![text("a"), text("b")]).unwrap();
    assert_eq!((p.layers.len(), ids), (2, vec![1, 2]));
    assert!(s.undo().unwrap().layers.is_empty());
    assert_eq!(s.redo().unwrap(), p);
}

#[test]
fn bad_input_is_refused() {
    let mut p = Project::default();
    let url = Command::AddLayer {
        layer: LayerSpec {
            content: Content::Image { path: "http://example.com/a.png".into() },
            name: None,
            start: None,
            end: None,
            ..LayerSpec::default()
        },
    };
    assert!(apply(&mut p, url).is_err());
    assert!(parse_color("#12").is_none() && parse_color("#é1234").is_none());
    assert_eq!(p, Project::default());
}

#[test]
fn every_template_builds() {
    for (name, _) in TEMPLATES {
        let mut p = Project::default();
        apply(&mut p, Command::Template { name: name.into(), title: "Hi".into(), at: None }).unwrap();
        assert!(!p.layers.is_empty(), "{name}");
    }
}

#[test]
fn split_trim_speed_and_move() {
    let mut p = Project { duration: 10.0, ..Project::default() };
    let content = Content::Video { path: "a.mp4".into(), offset: 1.0, volume: 1.0 };
    let layer = LayerSpec { content, name: None, start: Some(2.0), end: Some(8.0), ..LayerSpec::default() };
    let id = apply(&mut p, Command::AddLayer { layer }).unwrap().unwrap();
    let clip = |speed| Command::SetClip { id, speed: Some(speed), crop: None, fade_in: None, fade_out: None };
    apply(&mut p, clip(2.0)).unwrap();
    assert_eq!(p.layer(id).unwrap().end, 5.0);
    let second = apply(&mut p, Command::Split { id, t: 3.0 }).unwrap().unwrap();
    assert_eq!(p.layer(id).unwrap().end, 3.0);
    assert_eq!(p.layer(second).unwrap().source_time(3.0), Some(3.0));
    assert!(apply(&mut p, Command::Split { id, t: 4.0 }).is_err());

    let times = |id, start, end| Command::UpdateLayer {
        id,
        name: None,
        content: None,
        start: Some(start),
        end: Some(end),
        visible: None,
        blend: None,
    };
    // Trimming the left edge skips into the file; it cannot go before the file's start.
    apply(&mut p, times(second, 4.0, 5.0)).unwrap();
    assert_eq!(p.layer(second).unwrap().source_time(4.0), Some(5.0));
    apply(&mut p, times(second, 0.0, 5.0)).unwrap();
    assert_eq!(p.layer(second).unwrap().source_time(p.layer(second).unwrap().start), Some(0.0));
    // Moving carries the animation along.
    apply(&mut p, Command::Keyframe { id, prop: Prop::X, t: 2.5, value: 1.0, ease: Ease::Linear }).unwrap();
    apply(&mut p, times(id, 5.0, 6.0)).unwrap();
    assert_eq!(p.layer(id).unwrap().x.keys[0].t, 5.5);
}

fn video(p: &mut Project, start: f32, end: f32) -> u64 {
    let content = Content::Video { path: "a.mp4".into(), offset: 0.0, volume: 1.0 };
    let layer = LayerSpec { content, start: Some(start), end: Some(end), ..LayerSpec::default() };
    apply(p, Command::AddLayer { layer }).unwrap().unwrap()
}

fn spans(p: &Project) -> Vec<(f32, f32)> {
    let mut v: Vec<_> = p.layers.iter().map(|l| (l.start, l.end)).collect();
    v.sort_by(|a, b| a.0.total_cmp(&b.0));
    v
}

#[test]
fn old_projects_still_open() {
    let old = r##"{"name":"t","width":1280,"height":720,"fps":30,"duration":8.0,"background":"#101018","next_id":2,
        "layers":[{"id":1,"name":"Video 1","content":{"type":"video","path":"clip.mp4"},"start":0.0,"end":6.0,
        "visible":true,"x":{"value":640},"y":{"value":360},"scale":{"value":1},"rotation":{"value":0},
        "opacity":{"value":1},"blend":"normal","effects":[]}]}"##;
    let p: Project = serde_json::from_str(old).unwrap();
    assert_eq!((p.layers[0].speed, p.layers[0].volume.at(0.0), p.layers[0].row()), (1.0, 1.0, 1));
}

#[test]
fn split_parts_share_a_row_and_ripple_closes_the_gap() {
    let mut p = Project { duration: 10.0, ..Project::default() };
    let a = video(&mut p, 0.0, 9.0);
    let b = apply(&mut p, Command::Split { id: a, t: 3.0 }).unwrap().unwrap();
    let c = apply(&mut p, Command::Split { id: b, t: 6.0 }).unwrap().unwrap();
    assert!([b, c].iter().all(|id| p.layer(*id).unwrap().row() == a));
    // Even the part that gave the row its name can go.
    apply(&mut p, Command::RippleDelete { id: a }).unwrap();
    assert_eq!(spans(&p), [(0.0, 3.0), (3.0, 6.0)]);
    assert_eq!(p.layer(c).unwrap().source_time(3.0), Some(6.0));
}

#[test]
fn reversed_clips_keep_their_pictures_when_cut_and_trimmed() {
    let mut p = Project { duration: 10.0, ..Project::default() };
    let a = video(&mut p, 0.0, 8.0);
    let flags = Flags { reverse: Some(true), ..Flags::default() };
    apply(&mut p, Command::SetFlags { id: a, flags }).unwrap();
    let at = |p: &Project, id, t| p.layer(id).unwrap().source_time(t).unwrap();
    assert_eq!((at(&p, a, 0.0), at(&p, a, 6.0)), (8.0, 2.0));
    let b = apply(&mut p, Command::Split { id: a, t: 5.0 }).unwrap().unwrap();
    assert_eq!((at(&p, a, 1.0), at(&p, b, 6.0)), (7.0, 2.0));
    let trim = |id, start, end| Command::UpdateLayer {
        id,
        name: None,
        content: None,
        start: Some(start),
        end: Some(end),
        visible: None,
        blend: None,
    };
    apply(&mut p, trim(a, 1.0, 4.0)).unwrap();
    assert_eq!(at(&p, a, 2.0), 6.0);
}

#[test]
fn freeze_detach_keep_and_move() {
    let mut p = Project { duration: 10.0, ..Project::default() };
    let a = video(&mut p, 0.0, 6.0);
    let still = apply(&mut p, Command::Freeze { id: a, t: 2.0, seconds: 1.5 }).unwrap().unwrap();
    assert_eq!(spans(&p), [(0.0, 2.0), (2.0, 3.5), (3.5, 7.5)]);
    assert_eq!(p.layer(still).unwrap().source_time(3.0), Some(2.0));
    assert_eq!(p.layer(still).unwrap().loudness(3.0), 0.0);

    let mut p = Project { duration: 10.0, ..Project::default() };
    let a = video(&mut p, 1.0, 9.0);
    let sound = apply(&mut p, Command::DetachAudio { id: a }).unwrap().unwrap();
    assert_eq!((p.layer(a).unwrap().loudness(2.0), p.layer(sound).unwrap().loudness(2.0)), (0.0, 1.0));
    apply(&mut p, Command::KeepRanges { id: a, ranges: vec![[6.0, 8.0], [2.0, 4.0]] }).unwrap();
    p.layers.retain(|l| l.id != sound);
    let close = |x: &[(f32, f32)], y: &[(f32, f32)]| {
        x.len() == y.len() && x.iter().zip(y).all(|(a, b)| (a.0 - b.0).abs() + (a.1 - b.1).abs() < 0.01)
    };
    assert!(close(&spans(&p), &[(1.0, 3.0), (3.0, 5.0)]), "{:?}", spans(&p));

    let id = p.layers[0].id;
    apply(&mut p, Command::Keyframe { id, prop: Prop::X, t: 1.0, value: 5.0, ease: Ease::Hold }).unwrap();
    apply(&mut p, Command::MoveKeyframe { id, prop: Prop::X, from: 1.0, to: 2.0 }).unwrap();
    assert_eq!(p.layer(id).unwrap().x.keys, [Key { t: 2.0, v: 5.0, ease: Ease::Hold }]);
}

#[test]
fn rows_captions_and_templates() {
    let mut p = Project::default();
    let (a, b) = (video(&mut p, 0.0, 2.0), video(&mut p, 2.0, 4.0));
    let c = video(&mut p, 0.0, 1.0);
    apply(&mut p, Command::JoinRow { id: a, with: Some(b) }).unwrap();
    assert_eq!(p.layer(a).unwrap().row(), p.layer(b).unwrap().row());
    assert_eq!(p.layers.iter().map(|l| l.id).collect::<Vec<_>>(), [b, a, c]);
    apply(&mut p, Command::JoinRow { id: b, with: None }).unwrap();
    assert_ne!(p.layer(a).unwrap().row(), p.layer(b).unwrap().row());

    apply(&mut p, Command::MoveRow { id: c, by: -9 }).unwrap();
    assert_eq!((p.layers[0].id, p.media.len()), (c, 1));

    apply(&mut p, Command::Resize { width: 720, height: 1280 }).unwrap();
    let l = p.layer(c).unwrap();
    assert_eq!((l.x.at(0.0), l.y.at(0.0), l.scale.at(0.0)), (360.0, 640.0, 0.5625));
    apply(&mut p, Command::Resize { width: 1280, height: 720 }).unwrap();

    let srt = "1\r\n00:00:01,500 --> 00:00:02,000\r\nمرحبا\r\n\r\n2\r\n00:01:00,000 --> 00:01:02,000\r\na\r\nb\r\n";
    let captions = parse_srt(srt);
    assert_eq!((captions[0].start, captions[1].start, captions[1].text.as_str()), (1.5, 60.0, "a\nb"));
    let n = p.layers.len();
    apply(&mut p, Command::AddCaptions { captions, size: None, color: None }).unwrap();
    assert_eq!(p.layers[n].row(), p.layers[n + 1].row());

    for (name, _) in TEMPLATES {
        let n = p.layers.len();
        apply(&mut p, Command::Template { name: name.into(), title: "Hi".into(), at: Some(4.0) }).unwrap();
        assert!(p.layers.len() > n && p.layers[n..].iter().all(|l| l.start >= 4.0), "{name}");
        assert_eq!((p.width, p.duration), (1280, 9.0));
    }
    let mut ids: Vec<_> = p.layers.iter().map(|l| l.id).collect();
    ids.sort();
    ids.dedup();
    assert_eq!(ids.len(), p.layers.len(), "ids are unique");
}
