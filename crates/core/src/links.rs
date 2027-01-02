//! Layers that go along with another one: the child keeps its own numbers, which count from where its
//! parent was when they were linked, and everything the parent has done since is done to it too.
use crate::model::*;
use crate::space::{inverse, lean, Matrix};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// The layer that this one goes along with.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Link {
    pub layer: u64,
    /// Where the parent was when they were linked: nine numbers that turn and scale, by rows, and its place.
    pub rest: [f64; 12],
    /// Becomes transparent with the parent too.
    #[serde(default)]
    pub fade: bool,
}

/// Longest chain of parents.
const DEEP: usize = 30;

/// Turns, scales and moves places.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    pub a: Matrix,
    pub b: [f64; 3],
}

impl Frame {
    pub const SAME: Frame = Frame { a: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]], b: [0.0; 3] };

    pub fn turn(&self, v: [f64; 3]) -> [f64; 3] {
        self.a.map(|r| r[0] * v[0] + r[1] * v[1] + r[2] * v[2])
    }

    pub fn place(&self, v: [f64; 3]) -> [f64; 3] {
        let t = self.turn(v);
        [0, 1, 2].map(|i| t[i] + self.b[i])
    }

    /// First `first`, then this.
    fn after(&self, first: &Frame) -> Frame {
        let column = |c: usize| self.turn([first.a[0][c], first.a[1][c], first.a[2][c]]);
        let all = [column(0), column(1), column(2)];
        Frame { a: [0, 1, 2].map(|r| [0, 1, 2].map(|c| all[c][r])), b: self.place(first.b) }
    }

    fn undone(&self) -> Option<Frame> {
        let back = Frame { a: inverse(&self.a)?, b: [0.0; 3] };
        Some(Frame { b: back.turn(self.b).map(|v| -v), ..back })
    }

    fn of(l: &Layer, t: f32) -> Frame {
        let (sin, cos) = ((l.rotation.at(t) + l.push.turn) as f64).to_radians().sin_cos();
        let (s, up, side) = ((l.scale.at(t) * l.push.scale) as f64, l.tilt_x.at(t), l.tilt_y.at(t));
        let all = [[s * cos, s * sin, 0.0], [-s * sin, s * cos, 0.0], [0.0, 0.0, s]].map(|v| lean(v, up, side));
        let b = [l.x.at(t), l.y.at(t), l.z.at(t)].map(f64::from);
        Frame { a: [0, 1, 2].map(|r| [0, 1, 2].map(|c| all[c][r])), b }
    }

    fn rows(&self) -> [f64; 12] {
        std::array::from_fn(|i| if i < 9 { self.a[i / 3][i % 3] } else { self.b[i - 9] })
    }

    fn from_rows(v: &[f64; 12]) -> Frame {
        Frame { a: std::array::from_fn(|r| std::array::from_fn(|c| v[r * 3 + c])), b: [v[9], v[10], v[11]] }
    }

    /// How many times as large it makes things.
    fn size(&self) -> f64 {
        let [x, y, z] = self.a;
        let cross = [y[1] * z[2] - y[2] * z[1], y[2] * z[0] - y[0] * z[2], y[0] * z[1] - y[1] * z[0]];
        (x[0] * cross[0] + x[1] * cross[1] + x[2] * cross[2]).cbrt()
    }

    /// Stays in the plane of the canvas.
    fn flat(&self) -> bool {
        let small = self.size().abs() * 1e-6;
        [self.a[0][2], self.a[1][2], self.a[2][0], self.a[2][1]].iter().all(|v| v.abs() <= small)
    }

    fn near(&self, o: &Frame) -> bool {
        let all = self.rows().into_iter().zip(o.rows());
        all.enumerate().all(|(i, (a, b))| (a - b).abs() < if i < 9 { 1e-6 } else { 1e-3 })
    }
}

impl Frame {
    /// Scales what it is done to first.
    pub(crate) fn scale(&mut self, k: f64) {
        self.a = self.a.map(|r| r.map(|v| v * k));
    }
}

impl Link {
    /// Goes along when a canvas of size `old` becomes `new` and everything is drawn `k` times as large around its
    /// middle, and `deep` times as far away.
    pub fn moves(&mut self, old: [f32; 2], new: [f32; 2], k: f32, deep: f32) {
        let mut f = Frame::from_rows(&self.rest);
        f.scale(k as f64);
        for i in 0..2 {
            f.b[i] = new[i] as f64 / 2.0 + (f.b[i] - old[i] as f64 / 2.0) * k as f64;
        }
        f.b[2] *= deep as f64;
        self.rest = f.rows();
    }
}

impl Project {
    fn parent<'a>(&'a self, l: &'a Layer) -> Option<(&'a Link, &'a Layer)> {
        let link = l.parent.as_ref()?;
        Some((link, self.layer(link.layer).filter(|q| q.id != l.id)?))
    }

    /// The layer's parent, that one's parent, and so on.
    pub fn parents<'a>(&'a self, l: &'a Layer) -> Vec<&'a Layer> {
        let mut all: Vec<&'a Layer> = Vec::new();
        let mut next = self.parent(l);
        while let Some((_, q)) = next.filter(|(_, q)| all.len() < DEEP && !all.iter().any(|o| o.id == q.id)) {
            all.push(q);
            next = self.parent(q);
        }
        all
    }

    /// What its parents have done to a layer since they were linked. None without parents.
    pub fn carried(&self, l: &Layer, t: f32) -> Option<Frame> {
        self.carried_within(l, t, DEEP)
    }

    fn carried_within(&self, l: &Layer, t: f32, deep: usize) -> Option<Frame> {
        if deep == 0 {
            return None;
        }
        let (link, q) = self.parent(l)?;
        let own = Frame::of(q, t);
        let now = self.carried_within(q, t, deep - 1).map_or(own, |above| above.after(&own));
        Some(now.after(&Frame::from_rows(&link.rest).undone()?))
    }

    /// 0 to 1: how much the parents that take it along let the layer show.
    pub fn let_through(&self, l: &Layer, t: f32) -> f32 {
        let (mut all, mut l) = (1.0, l);
        for _ in 0..DEEP {
            let Some((_, q)) = self.parent(l).filter(|(link, _)| link.fade) else { break };
            all *= q.opacity.at(t).clamp(0.0, 1.0) * q.push.opacity;
            l = q;
        }
        all
    }

    /// How many times as large as by its own numbers its parents make a layer at most.
    pub fn grown(&self, l: &Layer) -> f32 {
        let (mut all, mut l) = (1.0, l);
        for _ in 0..DEEP {
            let Some((link, q)) = self.parent(l) else { break };
            let most = q.scale.keys.iter().map(|k| k.v.abs()).fold(q.scale.value.abs(), f32::max);
            all *= most / Frame::from_rows(&link.rest).size().abs().max(1e-6) as f32;
            l = q;
        }
        all
    }
}

/// Every moment at which one of these tracks has a key.
fn moments<'a>(tracks: impl Iterator<Item = &'a Track>) -> Vec<f32> {
    let mut all: Vec<f32> = tracks.flat_map(|t| t.keys.iter().map(|k| k.t)).collect();
    all.sort_by(f32::total_cmp);
    all.dedup_by(|a, b| (*a - *b).abs() < 1e-3);
    all
}

const PLACED: [Prop; 7] = [Prop::X, Prop::Y, Prop::Z, Prop::Scale, Prop::Rotation, Prop::TiltX, Prop::TiltY];

/// The layer's own numbers, in the order of `PLACED`, after `f` was done to it.
fn done_to(l: &Layer, t: f32, f: &Frame) -> [f32; 7] {
    let now = PLACED.map(|p| l.track(p).at(t));
    let [x, y, z, scale, turn, up, side] = now;
    let at = f.place([x, y, z].map(f64::from));
    let size = f.size();
    let angles = if f.flat() && up == 0.0 && side == 0.0 {
        [turn + f.a[1][0].atan2(f.a[0][0]).to_degrees() as f32, 0.0, 0.0]
    } else {
        let (sin, cos) = (turn as f64).to_radians().sin_cos();
        let [u, v, n] =
            [[cos, sin, 0.0], [-sin, cos, 0.0], [0.0, 0.0, 1.0]].map(|d| f.turn(lean(d, up, side)).map(|v| v / size));
        let side = (-n[0]).clamp(-1.0, 1.0).asin();
        [(-v[0]).atan2(u[0]), n[1].atan2(n[2]), side].map(|a| a.to_degrees() as f32)
    };
    [at[0] as f32, at[1] as f32, at[2] as f32, scale * size as f32, angles[0], angles[1], angles[2]]
}

/// Gives a layer's tracks these values at these moments, going straight from one to the next.
fn write(l: &mut Layer, all: &[(f32, [f32; 7])]) {
    for (i, prop) in PLACED.into_iter().enumerate() {
        let mut track = Track::fixed(all[0].1[i]);
        let angle = i >= 4;
        let moves = all.iter().any(|(_, v)| (v[i] - all[0].1[i]).abs() > 1e-3);
        if moves {
            let mut before = all[0].1[i];
            for (t, v) in all {
                // Angles go on from the last one and do not jump by a whole turn.
                let v = if angle { v[i] - ((v[i] - before) / 360.0).round() * 360.0 } else { v[i] };
                track.keys.push(Key { t: *t, v, ease: Ease::Linear });
                before = v;
            }
            thin(&mut track.keys, [0.05, 0.05, 0.05, 2e-4, 0.02, 0.02, 0.02][i]);
        }
        *l.track_mut(prop) = track;
    }
}

/// Enough steps to follow a movement closely, and not too many keys for a long one.
fn steps(gap: f32) -> usize {
    (gap * 30.0).ceil().clamp(1.0, 600.0) as usize
}

/// These moments and others between them, `each(gap)` steps for each gap.
fn between(times: &[f32], each: impl Fn(f32) -> usize) -> Vec<f32> {
    let step = |w: &[f32]| {
        let parts = each(w[1] - w[0]);
        (0..parts).map(|i| w[0] + (w[1] - w[0]) * i as f32 / parts as f32).collect::<Vec<f32>>()
    };
    times.windows(2).flat_map(step).chain(times.last().copied()).collect()
}

/// Leaves out the keys that lie on the way between others, `slack` off at most.
fn thin(keys: &mut Vec<Key>, slack: f32) {
    let mut kept = vec![keys[0]];
    let mut from = 0;
    for to in 2..keys.len() {
        let (a, b) = (keys[from], keys[to]);
        let on = |k: &Key| (a.v + (b.v - a.v) * (k.t - a.t) / (b.t - a.t) - k.v).abs() <= slack;
        // Not further than this, so that a long movement is soon looked through.
        if to - from > 200 || !keys[from + 1..to].iter().all(on) {
            from = to - 1;
            kept.push(keys[from]);
        }
    }
    kept.extend(keys.last().copied().filter(|_| keys.len() > 1));
    *keys = kept;
}

/// A copy of the layer without a parent that stays as it is at `t`. Its own movement goes on from there.
pub fn set_free(p: &Project, l: &Layer, t: f32) -> Layer {
    let mut free = Layer { parent: None, ..l.clone() };
    let through = p.let_through(l, t);
    if through != 1.0 {
        free.opacity.value *= through;
        free.opacity.keys.iter_mut().for_each(|k| k.v *= through);
    }
    let Some(f) = p.carried(l, t).filter(|f| !f.near(&Frame::SAME)) else { return free };
    let upright = f.flat() && [&l.tilt_x, &l.tilt_y].iter().all(|t| t.keys.is_empty() && t.value == 0.0);
    let level = f.flat() && f.a[1][0].abs() < 1e-9 && f.a[0][0] > 0.0;
    let keys = moments(PLACED.iter().map(|p| l.track(*p)));
    if keys.is_empty() {
        write(&mut free, &[(0.0, done_to(l, t, &f))]);
    } else if level {
        // Each number changes by itself, and the ways between the keys stay.
        let s = f.size() as f32;
        for (prop, k, more) in [
            (Prop::X, s, f.b[0] as f32),
            (Prop::Y, s, f.b[1] as f32),
            (Prop::Z, s, f.b[2] as f32),
            (Prop::Scale, s, 0.0),
        ] {
            let track = free.track_mut(prop);
            track.value = track.value * k + more;
            track.keys.iter_mut().for_each(|key| key.v = key.v * k + more);
        }
    } else {
        let even = PLACED.iter().flat_map(|p| &l.track(*p).keys).all(|k| k.ease == Ease::Linear);
        let times = between(&keys, |gap| if even && upright { 1 } else { steps(gap) });
        let all: Vec<_> = times.into_iter().map(|at| (at, done_to(l, at, &f))).collect();
        write(&mut free, &all);
    }
    free
}

/// A copy of the layer without a parent that moves as it does now, with keys of its own.
fn set_free_moving(p: &Project, l: &Layer) -> Layer {
    let parents = p.parents(l);
    let tracks = || parents.iter().flat_map(|q| PLACED.iter().map(|p| q.track(*p)).chain([&q.opacity]));
    let keys = moments(tracks());
    if keys.is_empty() {
        return set_free(p, l, l.start);
    }
    let own = moments(PLACED.iter().map(|p| l.track(*p)).chain([&l.opacity]));
    let mut times: Vec<f32> = keys.into_iter().chain(own).filter(|t| *t > l.start && *t < l.end).collect();
    times.extend([l.start, l.end]);
    times.sort_by(f32::total_cmp);
    times.dedup_by(|a, b| (*a - *b).abs() < 1e-3);
    let times = between(&times, steps);
    let mut free = Layer { parent: None, ..l.clone() };
    let at = |t: &f32| (*t, done_to(l, *t, &p.carried(l, *t).unwrap_or(Frame::SAME)));
    write(&mut free, &times.iter().map(at).collect::<Vec<_>>());
    let shown: Vec<(f32, f32)> = times.iter().map(|t| (*t, l.opacity.at(*t) * p.let_through(l, *t))).collect();
    if shown.iter().any(|s| (s.1 - l.opacity.at(s.0)).abs() > 1e-4) {
        free.opacity = Track::fixed(shown[0].1);
        free.opacity.keys = shown.into_iter().map(|(t, v)| Key { t, v, ease: Ease::Linear }).collect();
        thin(&mut free.opacity.keys, 2e-3);
    }
    free
}

/// The children of a layer that is about to go stay as they are.
pub(crate) fn release(p: &mut Project, id: u64) {
    let child = |l: &&Layer| l.parent.as_ref().is_some_and(|q| q.layer == id);
    let free: Vec<Layer> = p.layers.iter().filter(child).map(|l| set_free_moving(p, l)).collect();
    for l in free {
        if let Some(old) = p.layers.iter_mut().find(|o| o.id == l.id) {
            *old = l;
        }
    }
}

/// Links a layer to another one at `t`, or sets it free with None. It stays where it is at that moment.
pub(crate) fn set(p: &mut Project, i: usize, parent: Option<u64>, t: f32, fade: bool) -> Result<(), String> {
    let id = p.layers[i].id;
    if let Some(link) = p.layers[i].parent.as_mut().filter(|l| Some(l.layer) == parent) {
        link.fade = fade;
        return Ok(());
    }
    let mut free = set_free(p, &p.layers[i], t);
    if let Some(parent) = parent {
        let q = p.layer(parent).ok_or_else(|| format!("no layer {parent}"))?;
        if matches!(free.content, Content::Audio { .. }) || matches!(q.content, Content::Audio { .. }) {
            return Err("a sound has no place, so it cannot be linked".into());
        }
        let above = p.parents(q);
        if parent == id || above.iter().any(|o| o.id == id) {
            return Err("a layer cannot go along with itself or with what goes along with it".into());
        }
        if above.len() + 2 > DEEP {
            return Err("too many layers are linked one to the other".into());
        }
        let own = Frame::of(q, t);
        let now = p.carried(q, t).map_or(own, |above| above.after(&own));
        if now.undone().is_none() {
            return Err("the other layer has no size at this moment: choose another moment".into());
        }
        free.parent = Some(Link { layer: parent, rest: now.rows(), fade });
    }
    p.layers[i] = free;
    Ok(())
}

/// Changes where the parent was for the children of a layer whose own numbers were changed without moving it.
pub(crate) fn rest_changes(p: &mut Project, id: u64, f: impl Fn(&mut Frame)) {
    for link in p.layers.iter_mut().filter_map(|l| l.parent.as_mut()).filter(|l| l.layer == id) {
        let mut rest = Frame::from_rows(&link.rest);
        f(&mut rest);
        link.rest = rest.rows();
    }
}
