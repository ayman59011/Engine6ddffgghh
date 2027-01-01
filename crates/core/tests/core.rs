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
            x: None,
            y: None,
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
            x: None,
            y: None,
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
        apply(&mut p, Command::Template { name: name.into(), title: "Hi".into() }).unwrap();
        assert!(!p.layers.is_empty(), "{name}");
    }
}

#[test]
fn split_trim_speed_and_move() {
    let mut p = Project { duration: 10.0, ..Project::default() };
    let content = Content::Video { path: "a.mp4".into(), offset: 1.0, volume: 1.0 };
    let layer = LayerSpec { content, name: None, start: Some(2.0), end: Some(8.0), x: None, y: None };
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
