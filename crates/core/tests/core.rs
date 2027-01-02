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
        apply(&mut p, Command::Template { name: name.into(), title: "Hi".into(), at: None, more: Vec::new() }).unwrap();
        assert!(!p.layers.is_empty(), "{name}");
        // On a tall canvas, with a long title and words of its own.
        let mut p = Project { width: 1080, height: 1920, duration: 0.5, ..Project::default() };
        let title = "عنوان طويل جدًا لا يتسع له سطر واحد في هذه الصورة".to_string();
        let more = vec!["كلمة".to_string(); 6];
        apply(&mut p, Command::Template { name: name.into(), title, at: Some(1.0), more }).unwrap();
        assert!(p.layers.iter().all(|l| l.start >= 1.0 && l.end > l.start), "{name}");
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
        apply(&mut p, Command::Template { name: name.into(), title: "Hi".into(), at: Some(4.0), more: Vec::new() })
            .unwrap();
        assert!(p.layers.len() > n && p.layers[n..].iter().all(|l| l.start >= 4.0), "{name}");
        assert_eq!((p.width, p.duration), (1280, 9.0));
    }
    let mut ids: Vec<_> = p.layers.iter().map(|l| l.id).collect();
    ids.sort();
    ids.dedup();
    assert_eq!(ids.len(), p.layers.len(), "ids are unique");
}

#[test]
fn a_changing_speed_survives_cuts_trims_and_reverse() {
    let pace = |at, speed| Pace { at, speed };
    for reverse in [false, true] {
        let mut p = Project { duration: 60.0, ..Project::default() };
        let id = video(&mut p, 1.0, 9.0);
        let flags = Flags { reverse: Some(reverse), ..Flags::default() };
        apply(&mut p, Command::SetFlags { id, flags }).unwrap();
        let points = vec![pace(2.0, 1.0), pace(3.0, 0.25), pace(5.0, 0.25), pace(6.0, 2.0)];
        apply(&mut p, Command::SetPace { id, points }).unwrap();
        let whole = p.layer(id).unwrap().clone();
        let at = |p: &Project, id, t| p.layer(id).unwrap().source_time(t).unwrap();
        // The same part of the file plays: 2 s even, 2 s at a quarter, 2 s at double, and the changes between.
        let changes = 4f32.ln() / 0.75 + 8f32.ln() / 1.75;
        assert!((whole.end - whole.start - (2.0 + 8.0 + 1.0 + changes)).abs() < 1e-3, "{}", whole.end);
        let ends = (at(&p, id, whole.start), at(&p, id, whole.end));
        let (a, b) = if reverse { (ends.1, ends.0) } else { ends };
        assert!(a.abs() < 1e-3 && (b - 8.0).abs() < 1e-3, "{ends:?}");
        // The picture's speed is what was asked for.
        let middle = whole.start + if reverse { whole.end - whole.start - 6.0 } else { 6.0 };
        assert!(((at(&p, id, middle + 0.1) - at(&p, id, middle)).abs() / 0.1 - 0.25).abs() < 0.01);
        // Parts keep showing what the whole did.
        let later = apply(&mut p, Command::Split { id, t: 5.5 }).unwrap().unwrap();
        let trim = Command::UpdateLayer {
            id: later,
            name: None,
            content: None,
            start: Some(6.5),
            end: None,
            visible: None,
            blend: None,
        };
        apply(&mut p, trim).unwrap();
        for (id, t) in [(id, 1.5), (id, 4.0), (later, 6.5), (later, 9.0), (later, 12.0)] {
            let (now, then) = (at(&p, id, t), whole.source_time(t).unwrap());
            assert!((now - then).abs() < 2e-3, "{t}: {now} {then}");
        }
        // An even speed again gives the old length back.
        let mut q = Project { layers: vec![whole], ..p.clone() };
        apply(&mut q, Command::SetPace { id, points: vec![] }).unwrap();
        assert!((q.layers[0].end - 9.0).abs() < 1e-3);
        let bad = [vec![pace(1.0, 1.0)], vec![pace(2.0, 1.0), pace(1.0, 1.0)], vec![pace(0.0, 1.0), pace(1.0, 9.0)]];
        for points in bad {
            assert!(apply(&mut q, Command::SetPace { id, points }).is_err());
        }
    }
}

#[test]
fn own_curves_follow_their_handles() {
    for t in [0.1, 0.4, 0.8] {
        assert!((Ease::Curve([0.25, 0.25, 0.75, 0.75]).apply(t) - t).abs() < 1e-3);
    }
    // The same as cubic-bezier(.42, 0, 1, 1) in a browser.
    assert!((Ease::Curve([0.42, 0.0, 1.0, 1.0]).apply(0.5) - 0.3154).abs() < 2e-3);
    let mut p = Project::default();
    let id = video(&mut p, 0.0, 2.0);
    let key = |x1| Command::Keyframe { id, prop: Prop::X, t: 0.0, value: 1.0, ease: Ease::Curve([x1, 0.0, 1.0, 1.0]) };
    assert!(apply(&mut p, key(2.0)).is_err());
    apply(&mut p, key(0.2)).unwrap();
    let text = serde_json::to_string(&p).unwrap();
    assert_eq!(serde_json::from_str::<Project>(&text).unwrap(), p);
}

#[test]
fn later_clips_on_the_row_follow_a_change_of_speed() {
    let mut p = Project { duration: 10.0, ..Project::default() };
    let a = video(&mut p, 0.0, 9.0);
    let b = apply(&mut p, Command::Split { id: a, t: 3.0 }).unwrap().unwrap();
    let c = apply(&mut p, Command::Split { id: b, t: 6.0 }).unwrap().unwrap();
    let speed = |s| Command::SetClip { id: a, speed: Some(s), crop: None, fade_in: None, fade_out: None };
    apply(&mut p, speed(0.5)).unwrap();
    assert_eq!(spans(&p), [(0.0, 6.0), (6.0, 9.0), (9.0, 12.0)]);
    apply(&mut p, speed(1.0)).unwrap();
    assert_eq!(spans(&p), [(0.0, 3.0), (3.0, 6.0), (6.0, 9.0)]);
    // A gap is used up before anything moves.
    apply(&mut p, Command::RemoveLayer { id: b }).unwrap();
    apply(&mut p, speed(0.75)).unwrap();
    assert_eq!(spans(&p), [(0.0, 4.0), (6.0, 9.0)]);
    apply(&mut p, speed(0.25)).unwrap();
    assert_eq!((spans(&p), p.layer(c).unwrap().source_time(12.0)), (vec![(0.0, 12.0), (12.0, 15.0)], Some(6.0)));
}

#[test]
fn another_version_of_a_file_shows_the_same_moments() {
    let mut p = Project { duration: 20.0, ..Project::default() };
    let a = video(&mut p, 0.0, 9.0);
    let b = apply(&mut p, Command::Split { id: a, t: 4.0 }).unwrap().unwrap();
    let points = vec![Pace { at: 5.0, speed: 1.0 }, Pace { at: 7.0, speed: 0.5 }];
    apply(&mut p, Command::SetPace { id: b, points }).unwrap();
    let before = p.layer(b).unwrap().clone();
    apply(&mut p, Command::Relink { id: b, path: "b.mp4".into(), skipped: 3.0, larger: 1.0 }).unwrap();
    let after = p.layer(b).unwrap();
    assert_eq!((after.start, after.end), (before.start, before.end));
    for t in [4.0, 6.0, 8.5] {
        assert!((after.source_time(t).unwrap() + 3.0 - before.source_time(t).unwrap()).abs() < 1e-3);
    }
    assert!(p.media.contains(&"b.mp4".to_string()));
}

#[test]
fn groups_hold_through_cuts_and_end_when_one_is_left() {
    let s = store("groups");
    let (_, ids) = s.edit(vec![text("a"), text("b"), text("c")]).unwrap();
    let of = |p: &Project| ids.iter().map(|id| p.layer(*id).map_or(0, |l| l.group)).collect::<Vec<_>>();
    let p = s.edit(vec![Command::Group { ids: ids[..2].to_vec(), on: true }]).unwrap().0;
    let g = of(&p);
    assert!(g[0] != 0 && g[0] == g[1] && g[2] == 0);
    assert_eq!(of(&s.undo().unwrap()), [0, 0, 0]);
    assert_eq!(of(&s.redo().unwrap()), g);
    let p = s.edit(vec![Command::Split { id: ids[0], t: 1.0 }, Command::DuplicateLayer { id: ids[1] }]).unwrap().0;
    // Both halves stay, and a copy is on its own.
    assert_eq!(p.layers.iter().filter(|l| l.group == g[0]).count(), 3);
    assert!(s.edit(vec![Command::Group { ids: vec![ids[2], ids[2]], on: true }]).is_err());
    assert!(s.edit(vec![Command::Group { ids: vec![ids[2], 999], on: true }]).is_err());
    // A new id never repeats the number of a group.
    let mut p = Project::default();
    let ids: Vec<u64> = ["a", "b", "c"].iter().map(|w| apply(&mut p, text(w)).unwrap().unwrap()).collect();
    apply(&mut p, Command::Group { ids: ids.clone(), on: true }).unwrap();
    assert!(apply(&mut p, text("d")).unwrap().unwrap() > p.layers[0].group);
    apply(&mut p, Command::RemoveLayer { id: ids[0] }).unwrap();
    assert!(p.layer(ids[1]).unwrap().group != 0);
    apply(&mut p, Command::RemoveLayer { id: ids[1] }).unwrap();
    assert!(p.layers.iter().all(|l| l.group == 0));
}

#[test]
fn a_free_mask_goes_with_its_clip() {
    let s = store("outline");
    s.edit(vec![text("a")]).unwrap();
    let p = s.load().unwrap();
    let id = p.layers[0].id;
    let (start, end) = (p.layers[0].start, p.layers[0].end);
    let middle = (start + end) / 2.0;
    let points = |x: f32| vec![[x, 0.0], [x + 1.0, 0.0], [x, 1.0]];
    let keys = vec![OutlineKey { t: start, points: points(0.0) }, OutlineKey { t: end, points: points(1.0) }];
    let o = Outline { points: points(0.0), keys, ..Outline::default() };
    s.edit(vec![Command::SetOutline { id, outline: Some(o.clone()) }]).unwrap();
    s.edit(vec![Command::Split { id, t: middle }]).unwrap();
    let p = s.load().unwrap();
    assert!(p.layers.len() == 2 && p.layers.iter().all(|l| l.outline.as_ref().unwrap().at(middle) == points(0.5)));
    let l = p.layer(id).unwrap();
    let (start, end) = (Some(l.start + 1.0), Some(l.end + 1.0));
    let moved = Command::UpdateLayer { id, name: None, content: None, start, end, visible: None, blend: None };
    s.edit(vec![moved]).unwrap();
    assert_eq!(s.load().unwrap().layer(id).unwrap().outline.as_ref().unwrap().at(middle + 1.0), points(0.5));
    for _ in 0..3 {
        s.undo().unwrap();
    }
    assert_eq!(s.load().unwrap().layer(id).unwrap().outline, None);
    let bad = Outline { points: points(0.0)[..2].to_vec(), ..o };
    assert!(s.edit(vec![Command::SetOutline { id, outline: Some(bad) }]).is_err());
}

#[test]
fn the_camera_is_checked_and_follows_the_canvas() {
    let mut p = Project::default();
    let bad = Command::CameraKeyframe { prop: CameraProp::Zoom, t: 0.0, value: 0.0, ease: Ease::Linear };
    assert!(apply(&mut p, bad).is_err() && p.camera.is_none());
    let json =
        r#"{"op":"set_camera","camera":{"x":{"value":100},"zoom":{"value":1,"keys":[{"t":2,"v":2},{"t":0,"v":1}]}}}"#;
    let set: Command = serde_json::from_str(json).unwrap();
    apply(&mut p, set).unwrap();
    let c = p.camera.clone().unwrap();
    assert_eq!((c.x.value, c.zoom.keys[0].t, c.zoom.at(2.0), c.turn.value), (100.0, 0.0, 2.0, 0.0));
    let id = apply(&mut p, Command::AddLayer { layer: LayerSpec::default() }).unwrap().unwrap();
    apply(&mut p, Command::Set { id, prop: Prop::Z, value: 300.0 }).unwrap();
    let before = Plane::of(&p, &p.layers[0], 0.0).unwrap().to_canvas([10.0, 5.0]).unwrap();
    apply(&mut p, Command::Resize { width: 360, height: 640 }).unwrap();
    // Seen from the same place, in the smaller canvas.
    let after = Plane::of(&p, &p.layers[0], 0.0).unwrap().to_canvas([10.0, 5.0]).unwrap();
    let k = 360.0 / 1280.0;
    assert!((after[0] - 180.0 - (before[0] - 640.0) * k).abs() < 0.01, "{before:?} {after:?}");
    apply(&mut p, Command::SetCamera { camera: None }).unwrap();
    assert!(p.camera.is_none());
}

#[test]
fn another_version_of_a_picture_keeps_what_was_done_to_it() {
    let mut p = Project::default();
    let content = Content::Image { path: "a.png".into() };
    let id =
        apply(&mut p, Command::AddLayer { layer: LayerSpec { content, ..LayerSpec::default() } }).unwrap().unwrap();
    let wipe = Wipe { points: vec![[0.1, 0.1], [0.2, 0.2]], width: 0.1, soft: 0.0, restore: false };
    apply(&mut p, Command::SetErased { id, erased: vec![wipe] }).unwrap();
    apply(&mut p, Command::Relink { id, path: "edited/a.png".into(), skipped: 0.0, larger: 1.0 }).unwrap();
    assert_eq!(p.layers[0].content, Content::Image { path: "edited/a.png".into() });
    assert!(p.layers[0].erased.len() == 1 && p.media.contains(&"edited/a.png".to_string()));
    let text = Command::AddLayer { layer: LayerSpec::default() };
    let id = apply(&mut p, text).unwrap().unwrap();
    assert!(apply(&mut p, Command::Relink { id, path: "b.png".into(), skipped: 0.0, larger: 1.0 }).is_err());
}

#[test]
fn pages_keep_their_own_things_while_others_are_open() {
    // A project from before there were pages.
    let old = serde_json::json!({
        "name": "a", "width": 1240, "height": 1754, "fps": 30, "duration": 5.0, "background": "#ffffff",
        "layers": [], "next_id": 1,
    });
    let mut p: Project = serde_json::from_value(old).unwrap();
    assert_eq!(p.page_ids(), [0]);
    let text = |p: &mut Project, s: &str| {
        let content = Content::Text { text: s.into(), size: 50.0, color: "#000000".into(), font: String::new() };
        apply(p, Command::AddLayer { layer: LayerSpec { content, ..Default::default() } }).unwrap().unwrap()
    };
    let (a, b) = (text(&mut p, "one"), text(&mut p, "two"));
    apply(&mut p, Command::Group { ids: vec![a, b], on: true }).unwrap();
    let first = p.clone();

    let second = apply(&mut p, Command::AddPage { name: Some("in".into()) }).unwrap().unwrap();
    assert!(p.layers.is_empty() && p.page == second && (p.width, p.height) == (1240, 1754));
    apply(&mut p, Command::Resize { width: 600, height: 400 }).unwrap();
    let c = text(&mut p, "three");
    assert!(apply(&mut p, Command::RemoveLayer { id: a }).unwrap_err().contains("page 0"));
    assert_eq!((p.page_of(a), p.page_of(c), p.page_of(99)), (Some(0), Some(second), None));

    // Going there and back changes nothing.
    let here = p.clone();
    apply(&mut p, Command::OpenPage { id: 0 }).unwrap();
    assert_eq!((&p.layers, p.width, p.page_ids()), (&first.layers, 1240, vec![0, second]));
    apply(&mut p, Command::OpenPage { id: second }).unwrap();
    assert_eq!(p, here);

    // A copy shares no number with its original, and keeps what belongs together.
    let third = apply(&mut p, Command::DuplicatePage { id: 0 }).unwrap().unwrap();
    assert_eq!(p.page_ids(), [0, third, second]);
    assert_eq!((p.page, p.layers.len()), (third, 2));
    assert!(p.layers[0].group != 0 && p.layers[0].group == p.layers[1].group);
    text(&mut p, "four");
    let mut all: Vec<u64> = p.all_layers().map(|l| l.id).chain(p.page_ids()).collect();
    all.sort_unstable();
    all.dedup();
    assert_eq!(all.len(), 2 + 1 + 3 + 3);
    assert!(all.iter().all(|id| *id < p.next_id));

    apply(&mut p, Command::MovePage { id: third, index: 9 }).unwrap();
    assert_eq!((p.page_ids(), p.page), (vec![0, second, third], third));
    apply(&mut p, Command::RemovePage { id: 0 }).unwrap();
    assert_eq!((p.page_ids(), p.page), (vec![second, third], third));
    apply(&mut p, Command::RemovePage { id: third }).unwrap();
    assert_eq!((p.page, p.page_name.as_str(), p.width), (second, "in", 600));
    assert!(apply(&mut p, Command::RemovePage { id: second }).is_err());
    let copy: Project = serde_json::from_str(&serde_json::to_string(&p).unwrap()).unwrap();
    assert_eq!(copy, p);
}

#[test]
fn undo_goes_to_the_page_that_was_changed() {
    let path = std::env::temp_dir().join(format!("studio-pages-{}.json", std::process::id()));
    for kind in ["json", "history", "lock"] {
        let _ = std::fs::remove_file(path.with_extension(kind));
    }
    let store = Store::open(&path).unwrap();
    let (_, made) = store.edit(vec![Command::AddPage { name: None }]).unwrap();
    let second = made[0];
    let color = |c: &str| Command::SetCanvas {
        name: None,
        width: None,
        height: None,
        fps: None,
        duration: None,
        background: Some(c.into()),
    };
    store.edit(vec![color("#ff0000")]).unwrap();
    store.edit(vec![Command::OpenPage { id: 0 }]).unwrap();
    // The change was on the second page, and looking at the first is no step of its own.
    let p = store.undo().unwrap();
    assert_eq!((p.page, p.background.as_str()), (second, "#101018"));
    store.edit(vec![Command::OpenPage { id: 0 }]).unwrap();
    let p = store.redo().unwrap();
    assert_eq!((p.page, p.background.as_str()), (second, "#ff0000"), "redo is still there after looking around");
    store.undo().unwrap();
    assert_eq!(store.undo().unwrap().page_ids(), [0]);

    // Work for a layer on a page that is no longer open.
    let mut p = store.load().unwrap();
    let content = Content::Rect { width: 9.0, height: 9.0, color: "#ffffff".into(), radius: 0.0 };
    let id = apply(&mut p, Command::AddLayer { layer: LayerSpec { content, ..Default::default() } }).unwrap().unwrap();
    apply(&mut p, Command::AddPage { name: None }).unwrap();
    let open = p.page;
    for c in pages::on_page_of(&p, id, vec![Command::Set { id, prop: Prop::X, value: 7.0 }]) {
        apply(&mut p, c).unwrap();
    }
    assert_eq!((p.page, p.pages[0].layers[0].x.value), (open, 7.0));
    for kind in ["json", "history", "lock"] {
        let _ = std::fs::remove_file(path.with_extension(kind));
    }
}

#[test]
fn a_still_page_is_shown_when_everything_is_there() {
    let mut p = Project { duration: 10.0, ..Project::default() };
    let mut add = |start: f32, end: f32| {
        let content = Content::Rect { width: 9.0, height: 9.0, color: "#ffffff".into(), radius: 0.0 };
        let layer = LayerSpec { content, start: Some(start), end: Some(end), ..Default::default() };
        apply(&mut p, Command::AddLayer { layer }).unwrap().unwrap()
    };
    add(0.0, 10.0);
    let id = add(2.0, 6.0);
    add(3.0, 5.0);
    let enter = Some(Transition { kind: TransitionKind::Fade, seconds: 1.5 });
    apply(&mut p, Command::SetTransitions { id, enter, exit: None }).unwrap();
    let t = p.best_moment();
    assert!(t > 3.5 && t < 5.0, "{t}");
    assert_eq!(Project::default().best_moment(), 0.0);
    assert_eq!(pages::pixels_per_inch(1240, 1754).round(), 150.0);
    assert_eq!(pages::pixels_per_inch(1754, 1240).round(), 150.0);
    assert_eq!(pages::pixels_per_inch(1004, 650).round(), 300.0);
}

#[test]
fn a_larger_version_keeps_its_size_on_the_canvas() {
    let mut p = Project { duration: 20.0, ..Project::default() };
    let id = video(&mut p, 0.0, 9.0);
    let cutout = Cutout { path: "who.mp4".into(), from: 2.0, to: 9.0, blur: 10.0, edge: 0.0 };
    apply(&mut p, Command::SetCutout { id, cutout: Some(cutout) }).unwrap();
    let skin = Skin { path: "skin.mp4".into(), from: 2.0, to: 9.0, smooth: 0.6, even: 0.3, light: 0.0 };
    apply(&mut p, Command::SetSkin { id, skin: Some(skin.clone()) }).unwrap();
    assert!(p.paths_mut().iter().any(|p| *p == "skin.mp4"));
    apply(&mut p, Command::SetEffects { id, effects: vec![Effect::Blur { radius: 6.0 }] }).unwrap();
    let scale = p.layer(id).unwrap().scale.value;
    let old = serde_json::json!({ "op": "relink", "id": id, "path": "b.mp4", "skipped": 0.0 });
    assert!(matches!(serde_json::from_value(old), Ok(Command::Relink { larger: 1.0, .. })));
    apply(&mut p, Command::Relink { id, path: "b.mp4".into(), skipped: 1.5, larger: 2.0 }).unwrap();
    let l = p.layer(id).unwrap();
    assert_eq!(l.scale.value, scale / 2.0);
    assert_eq!(l.effects, [Effect::Blur { radius: 12.0 }]);
    let s = l.skin.as_ref().unwrap();
    assert_eq!((s.from, s.to, s.smooth), (0.5, 7.5, 0.6));
    let c = l.cutout.as_ref().unwrap();
    assert_eq!((c.from, c.to, c.blur), (0.5, 7.5, 20.0));
    // Another file with the same size may show other things.
    let mut other = p.clone();
    apply(&mut other, Command::Relink { id, path: "c.mp4".into(), skipped: 0.0, larger: 1.0 }).unwrap();
    assert!(other.layer(id).unwrap().skin.is_none() && other.layer(id).unwrap().cutout.is_none());
    let bad = |smooth, light| Command::SetSkin { id, skin: Some(Skin { smooth, light, ..skin.clone() }) };
    assert!(apply(&mut p, bad(1.2, 0.0)).is_err() && apply(&mut p, bad(0.0, f32::NAN)).is_err());
    let none = Command::Relink { id, path: "c.mp4".into(), skipped: 0.0, larger: 0.0 };
    assert!(apply(&mut p, none).is_err());
}
