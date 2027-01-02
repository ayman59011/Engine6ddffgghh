//! Layers that go along with others.
use studio_core::*;

fn rect(p: &mut Project, x: f32, y: f32) -> u64 {
    let layer = LayerSpec { x: Some(x), y: Some(y), ..LayerSpec::default() };
    apply(p, Command::AddLayer { layer }).unwrap().unwrap()
}

fn set(p: &mut Project, id: u64, all: &[(Prop, f32)]) {
    for (prop, value) in all {
        apply(p, Command::Set { id, prop: *prop, value: *value }).unwrap();
    }
}

fn key(p: &mut Project, id: u64, prop: Prop, t: f32, value: f32) {
    apply(p, Command::Keyframe { id, prop, t, value, ease: Ease::EaseInOut }).unwrap();
}

fn link(p: &mut Project, id: u64, parent: Option<u64>, t: f32) {
    apply(p, Command::SetParent { id, parent, t, fade: false }).unwrap();
}

/// Where the corners of a layer are seen.
fn corners(p: &Project, id: u64, t: f32) -> Vec<[f32; 2]> {
    let plane = Plane::of(p, p.layer(id).unwrap(), t).unwrap();
    [[0.0, 0.0], [100.0, 0.0], [0.0, 60.0]].map(|at| plane.to_canvas(at).unwrap()).to_vec()
}

fn same(a: &[[f32; 2]], b: &[[f32; 2]], far: f32) -> bool {
    a.iter().flatten().zip(b.iter().flatten()).all(|(a, b)| (a - b).abs() < far)
}

#[test]
fn a_child_stays_in_place_and_then_goes_along() {
    let mut p = Project { duration: 4.0, ..Project::default() };
    let (parent, child) = (rect(&mut p, 300.0, 200.0), rect(&mut p, 400.0, 200.0));
    set(&mut p, parent, &[(Prop::Rotation, 30.0), (Prop::Scale, 1.5)]);
    set(&mut p, child, &[(Prop::Rotation, 10.0), (Prop::Scale, 0.5)]);
    let before = corners(&p, child, 1.0);
    link(&mut p, child, Some(parent), 1.0);
    assert!(same(&before, &corners(&p, child, 1.0), 0.01));
    // A quarter of a turn and twice as large, around the parent.
    set(&mut p, parent, &[(Prop::Rotation, 120.0), (Prop::Scale, 3.0), (Prop::X, 350.0)]);
    assert!(same(&corners(&p, child, 1.0)[..1], &[[350.0, 400.0]], 0.01), "{:?}", corners(&p, child, 1.0));
    // Set free, it stays there with numbers of its own.
    let before = corners(&p, child, 1.0);
    link(&mut p, child, None, 1.0);
    let l = p.layer(child).unwrap();
    assert!(l.parent.is_none() && same(&before, &corners(&p, child, 1.0), 0.01));
    assert!((l.rotation.value - 100.0).abs() < 1e-3 && (l.scale.value - 1.0).abs() < 1e-3);
}

#[test]
fn a_child_keeps_its_own_movement_and_every_way_of_leaving_keeps_its_place() {
    let mut p = Project { duration: 4.0, ..Project::default() };
    let all: Vec<u64> = (0..3).map(|i| rect(&mut p, 300.0 + 100.0 * i as f32, 200.0)).collect();
    let (top, middle, child) = (all[0], all[1], all[2]);
    link(&mut p, middle, Some(top), 0.0);
    link(&mut p, child, Some(middle), 0.0);
    key(&mut p, top, Prop::Rotation, 0.0, 0.0);
    key(&mut p, top, Prop::Rotation, 4.0, 720.0);
    key(&mut p, top, Prop::X, 1.0, 300.0);
    key(&mut p, top, Prop::X, 3.0, 700.0);
    set(&mut p, middle, &[(Prop::TiltY, 30.0)]);
    key(&mut p, child, Prop::Y, 0.5, 200.0);
    key(&mut p, child, Prop::Y, 2.5, 260.0);
    let times: Vec<f32> = (0..=16).map(|i| i as f32 * 0.25).collect();
    let before: Vec<_> = times.iter().map(|t| corners(&p, child, *t)).collect();
    // Free at one moment.
    for t in [0.0, 1.3, 2.5] {
        let mut free = p.clone();
        link(&mut free, child, None, t);
        assert!(same(&corners(&p, child, t), &corners(&free, child, t), 0.3), "{t}");
        // To another parent at once.
        link(&mut free, child, Some(top), t);
        assert!(same(&corners(&p, child, t), &corners(&free, child, t), 0.3), "{t}");
    }
    // Without its parents it still moves as before.
    for gone in [middle, top] {
        let mut alone = p.clone();
        apply(&mut alone, Command::RemoveLayer { id: gone }).unwrap();
        assert!(alone.layer(child).unwrap().x.keys.len() < 130);
        for (t, before) in times.iter().zip(&before) {
            assert!(
                same(before, &corners(&alone, child, *t), 1.5),
                "{gone} {t} {before:?} {:?}",
                corners(&alone, child, *t)
            );
        }
    }
    assert!(apply(&mut p, Command::SetParent { id: top, parent: Some(child), t: 0.0, fade: false }).is_err());
    assert!(apply(&mut p, Command::SetParent { id: top, parent: Some(top), t: 0.0, fade: false }).is_err());
    assert!(apply(&mut p, Command::SetParent { id: top, parent: Some(99), t: 0.0, fade: false }).is_err());
}

#[test]
fn links_survive_copies_sizes_and_bad_files() {
    let mut p = Project { width: 1000, height: 500, duration: 4.0, ..Project::default() };
    let (parent, child) = (rect(&mut p, 300.0, 200.0), rect(&mut p, 400.0, 200.0));
    apply(&mut p, Command::SetParent { id: child, parent: Some(parent), t: 0.0, fade: true }).unwrap();
    set(&mut p, parent, &[(Prop::Rotation, 90.0), (Prop::Opacity, 0.5)]);
    assert_eq!(p.let_through(p.layer(child).unwrap(), 0.0), 0.5);
    let seen = corners(&p, child, 0.0);
    // Another page with numbers of its own.
    let mut two = p.clone();
    let page = two.page;
    apply(&mut two, Command::DuplicatePage { id: page }).unwrap();
    let new = two.layers[1].clone();
    assert!(new.id != child && new.parent.as_ref().unwrap().layer == two.layers[0].id);
    assert!(same(&seen, &corners(&two, new.id, 0.0), 0.01));
    // Everything twice as large.
    let mut large = p.clone();
    apply(&mut large, Command::Resize { width: 2000, height: 1000 }).unwrap();
    let twice: Vec<[f32; 2]> = seen.iter().map(|c| [c[0] * 2.0, c[1] * 2.0]).collect();
    assert!(same(&twice[..1], &corners(&large, child, 0.0)[..1], 0.01));
    // Pasted elsewhere it has no parent, whatever its number.
    let layer = Box::new(p.layer(child).unwrap().clone());
    let pasted = apply(&mut p, Command::Paste { layer, start: 0.0 }).unwrap().unwrap();
    assert!(p.layer(pasted).unwrap().parent.is_none());
    // A file with a ring or a parent that is not there.
    let link = p.layer(child).unwrap().parent.clone().unwrap();
    p.layers[0].parent = Some(Link { layer: child, ..link.clone() });
    corners(&p, child, 0.0);
    p.in_space(p.layer(child).unwrap());
    p.layers[0].parent = Some(Link { layer: 999, ..link });
    corners(&p, child, 0.0);
}
