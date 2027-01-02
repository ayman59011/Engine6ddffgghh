//! Makes a layer, or a clip's own free mask, go along with something that moves in a video.
use crate::edited::span;
use std::path::Path;
use studio_core::{Command, Content, Ease, Key, Layer, Outline, OutlineKey, Plane, Project, Prop};
use studio_render::{media, track};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ask {
    /// The clip in which something moves.
    pub video: u64,
    /// When it was marked, on the project timeline.
    pub time: f32,
    /// Left, top, width and height of the mark, as fractions of the clip's picture before any crop.
    pub area: [f32; 4],
    /// The layer that goes along. None for the free mask of the clip itself.
    pub follower: Option<u64>,
    /// It grows and shrinks too.
    pub size: bool,
}

/// What was found in the video.
pub struct Found {
    ask: Ask,
    /// The clip as it was.
    clip: Layer,
    spots: Vec<track::Spot>,
    /// Size of the video's picture.
    picture: (f32, f32),
}

/// A moment of the movement: time, place and size.
type Step = [f32; 4];

/// Follows the mark through the whole clip. `tell` gets the part done and stops the work by returning false.
pub fn find(p: &Project, base: &Path, ask: Ask, tell: &mut dyn FnMut(f32) -> bool) -> Result<Found, String> {
    let l = p.layer(ask.video).ok_or_else(|| format!("no layer {}", ask.video))?;
    let Content::Video { path, .. } = &l.content else { return Err("only a video can be worked on like this".into()) };
    if l.freeze.is_some() {
        return Err("nothing moves in a frozen clip".into());
    }
    if let Some(id) = ask.follower {
        let f = p.layer(id).ok_or_else(|| format!("no layer {id}"))?;
        if id == ask.video || matches!(f.content, Content::Audio { .. }) {
            return Err("choose another layer with a picture to go along".into());
        }
    }
    let at = l.source_time(ask.time).filter(|_| ask.time >= l.start && ask.time < l.end);
    let at = at.ok_or("the marked moment must be inside the clip")?;
    let file = base.join(path);
    let info = media::probe(&file)?;
    let length = if info.duration > 0.0 { info.duration } else { f32::INFINITY };
    let (from, to) = span(l, length);
    if to - from < 0.1 {
        return Err("this clip is too short".into());
    }
    let spots = track::follow(&file, (from, to), at, ask.area, tell)?;
    Ok(Found { ask, clip: l.clone(), spots: calm(&spots), picture: (info.width as f32, info.height as f32) })
}

/// A place in a clip's whole picture, in pixels from the middle of what the crop leaves.
fn inside(l: &Layer, picture: (f32, f32), [x, y]: [f32; 2]) -> [f32; 2] {
    let c = l.crop;
    [(x - (1.0 + c.left - c.right) / 2.0) * picture.0, (y - (1.0 + c.top - c.bottom) / 2.0) * picture.1]
}

/// Where a place in a clip's whole picture is on the canvas, and how large the picture is there.
fn on_canvas(p: &Project, l: &Layer, picture: (f32, f32), t: f32, at: [f32; 2]) -> Option<([f32; 2], f32)> {
    let plane = Plane::of(p, l, t)?;
    let at = inside(l, picture, at);
    Some((plane.to_canvas(at)?, plane.scale_at(at)))
}

/// Takes out the tremble from one frame to the next, which is too small to see in what was followed
/// but shows in a still text beside it.
fn calm(spots: &[track::Spot]) -> Vec<track::Spot> {
    let one = |i: usize| {
        let reach = i.min(spots.len() - 1 - i).min(2);
        let part = |d: usize| [[1.0, 0.0, 0.0], [2.0, 1.0, 0.0], [6.0, 4.0, 1.0]][reach][d];
        let mut sum = [0.0; 4];
        for (k, p) in spots[i - reach..=i + reach].iter().enumerate() {
            let w = part(k.abs_diff(reach));
            for (sum, v) in sum.iter_mut().zip([1.0, p.x, p.y, p.size]) {
                *sum += w * v;
            }
        }
        track::Spot { t: spots[i].t, x: sum[1] / sum[0], y: sum[2] / sum[0], size: sum[3] / sum[0] }
    };
    (0..spots.len()).map(one).collect()
}

/// Leaves out the steps that lie on a straight line between others. `far` is how much a place may be off.
fn simplify(steps: &[Step], far: f32) -> Vec<Step> {
    let mut keep = vec![false; steps.len()];
    let (Some(first), Some(last)) = (keep.first().map(|_| 0), steps.len().checked_sub(1)) else { return Vec::new() };
    (keep[first], keep[last]) = (true, true);
    let mut open = vec![(first, last)];
    while let Some((a, b)) = open.pop() {
        let (p, q) = (steps[a], steps[b]);
        let off = |i: &usize| {
            let s = steps[*i];
            let k = (s[0] - p[0]) / (q[0] - p[0]).max(1e-6);
            let miss = |v: usize| s[v] - p[v] - (q[v] - p[v]) * k;
            // A hundredth in size counts as much as the largest miss in place.
            (miss(1).hypot(miss(2)) / far).max(miss(3).abs() / s[3].max(1e-3) / 0.01)
        };
        let worst = (a + 1..b).map(|i| (i, off(&i))).max_by(|x, y| x.1.total_cmp(&y.1));
        if let Some((i, _)) = worst.filter(|w| w.1 > 1.0) {
            keep[i] = true;
            open.extend([(a, i), (i, b)]);
        }
    }
    steps.iter().zip(keep).filter(|s| s.1).map(|s| *s.0).collect()
}

impl Found {
    /// The mark's place as fractions of the clip's picture, and its size, at each frame where it was seen.
    fn steps(&self, fps: u32) -> Vec<Step> {
        let (Some(first), Some(last)) = (self.spots.first(), self.spots.last()) else { return Vec::new() };
        let fps = fps.max(1) as f32;
        let frames = (self.clip.start * fps).ceil() as i64..(self.clip.end * fps).ceil() as i64;
        let step = |n: i64| {
            let t = n as f32 / fps;
            let s = self.clip.source_time(t)?;
            if s < first.t - 0.03 || s > last.t + 0.03 {
                return None;
            }
            let next = self.spots.partition_point(|p| p.t <= s).clamp(1, self.spots.len().max(2) - 1);
            let (a, b) = (self.spots[next - 1], *self.spots.get(next).unwrap_or(last));
            let k = ((s - a.t) / (b.t - a.t).max(1e-6)).clamp(0.0, 1.0);
            let mix = |a: f32, b: f32| a + (b - a) * k;
            Some([t, mix(a.x, b.x), mix(a.y, b.y), mix(a.size, b.size)])
        };
        frames.filter_map(step).collect()
    }

    /// When it was seen on the project timeline, and whether that is less than the whole clip.
    pub fn seen(&self, fps: u32) -> (f32, f32, bool) {
        let steps = self.steps(fps);
        let (Some(a), Some(b)) = (steps.first(), steps.last()) else { return (0.0, 0.0, true) };
        let (from, to) = (a[0], b[0]);
        (from, to, from > self.clip.start + 0.3 || to < self.clip.end - 0.3)
    }

    /// The commands that make the follower go along, or None if the clip has changed meanwhile.
    pub fn commands(&self, p: &Project) -> Option<Vec<Command>> {
        let l = p.layer(self.ask.video)?;
        let was = &self.clip;
        let same = l.content == was.content
            && (l.start, l.end, l.speed, l.reverse, l.freeze)
                == (was.start, was.end, was.speed, was.reverse, was.freeze)
            && l.pace == was.pace;
        let steps = self.steps(p.fps);
        if !same || steps.len() < 2 {
            return None;
        }
        let t0 = self.ask.time;
        let [x, y, w, h] = self.ask.area;
        let middle = [x + w / 2.0, y + h / 2.0];
        let size = |s: f32| if self.ask.size { s } else { 1.0 };
        let Some(id) = self.ask.follower else {
            return Some(vec![Command::SetOutline { id: l.id, outline: Some(self.mask(l, &steps, middle, size)) }]);
        };
        let f = p.layer(id)?;
        let (from, scale) = on_canvas(p, l, self.picture, t0, middle)?;
        // Its place is on the canvas as that lies at its own depth.
        let ground = Plane::ground(p, f, t0)?;
        let place = [f.x.at(t0), f.y.at(t0)];
        let (on, own, s0) = (ground.to_canvas(place)?, ground.scale_at(place), f.scale.at(t0));
        // It stays on the same side of what it follows, nearer or further as that changes in size.
        let (dx, dy) = (on[0] - from[0], on[1] - from[1]);
        let along = |[t, x, y, s]: Step| {
            let ([x, y], now) = on_canvas(p, l, self.picture, t, [x, y])?;
            let k = size(s * now / scale);
            let ground = Plane::ground(p, f, t)?;
            let place = ground.to_layer([x + dx * k, y + dy * k])?;
            Some([t, place[0], place[1], s0 * k * own / ground.scale_at(place)])
        };
        let path: Vec<Step> = steps.into_iter().filter_map(along).collect();
        if path.len() < 2 {
            return None;
        }
        let few = simplify(&path, p.width.max(p.height) as f32 * 0.0015);
        let keys = |v: usize| few.iter().map(|s| Key { t: s[0], v: s[v], ease: Ease::Linear }).collect();
        let mut all = vec![
            Command::SetKeyframes { id, prop: Prop::X, keys: keys(1) },
            Command::SetKeyframes { id, prop: Prop::Y, keys: keys(2) },
        ];
        if self.ask.size {
            all.push(Command::SetKeyframes { id, prop: Prop::Scale, keys: keys(3) });
        }
        all.push(Command::Follow { id, of: Some(l.id) });
        // Moved in time later, the two stay together.
        if l.group == 0 || l.group != f.group {
            let with =
                |o: &&Layer| [l.id, f.id].contains(&o.id) || (o.group != 0 && [l.group, f.group].contains(&o.group));
            all.push(Command::Group { ids: p.layers.iter().filter(with).map(|l| l.id).collect(), on: true });
        }
        Some(all)
    }

    /// The clip's free mask, or a box where there is none, carried along.
    fn mask(&self, l: &Layer, steps: &[Step], [cx, cy]: [f32; 2], size: impl Fn(f32) -> f32) -> Outline {
        let [x, y, w, h] = self.ask.area;
        let box_ = vec![[x, y], [x + w, y], [x + w, y + h], [x, y + h]];
        let mut o = l.outline.clone().unwrap_or(Outline { points: box_, ..Outline::default() });
        let shape = o.at(self.ask.time);
        // In pixels, so that both directions count the same.
        let (w, h) = self.picture;
        let path: Vec<Step> = steps.iter().map(|s| [s[0], s[1] * w, s[2] * h, size(s[3])]).collect();
        let key = |[t, x, y, k]: Step| OutlineKey {
            t,
            points: shape
                .iter()
                .map(|p| [x / w + (p[0] - cx) * k, y / h + (p[1] - cy) * k].map(|v| v.clamp(-20.0, 20.0)))
                .collect(),
        };
        o.keys = simplify(&path, w.max(h) * 0.0015).into_iter().map(key).collect();
        o.points = shape.clone();
        o
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use studio_core::{apply, LayerSpec};

    fn project() -> Project {
        let mut p = Project { width: 1000, height: 500, fps: 10, duration: 4.0, ..Project::default() };
        for content in [
            Content::Video { path: "a.mp4".into(), offset: 2.0, volume: 1.0 },
            Content::Rect { width: 50.0, height: 50.0, color: "#ff0000".into(), radius: 0.0 },
        ] {
            let layer = LayerSpec { content, start: Some(0.0), end: Some(4.0), ..LayerSpec::default() };
            apply(&mut p, Command::AddLayer { layer }).unwrap();
        }
        p.layers[0].scale.value = 2.0;
        p
    }

    /// Moves right at an even speed, doubling in size in 4 seconds, then is lost at 3.
    fn found(p: &Project, follower: Option<u64>, size: bool) -> Found {
        let spot = |i: i32| {
            let t = i as f32 / 30.0;
            track::Spot { t: 2.0 + t, x: 0.2 + 0.1 * t, y: 0.5, size: 1.0 + t / 4.0 }
        };
        let ask = Ask { video: p.layers[0].id, time: 0.0, area: [0.1, 0.4, 0.2, 0.2], follower, size };
        Found { ask, clip: p.layers[0].clone(), spots: (0..=90).map(spot).collect(), picture: (500.0, 250.0) }
    }

    #[test]
    fn a_layer_goes_along_and_keeps_its_distance() {
        let mut p = project();
        let id = p.layers[1].id;
        // Above what it follows, which is at 200, 250 on the canvas.
        (p.layers[1].x.value, p.layers[1].y.value) = (200.0, 150.0);
        let f = found(&p, Some(id), true);
        assert_eq!(f.seen(10), (0.0, 3.0, true));
        let commands = f.commands(&p).unwrap();
        for c in commands {
            apply(&mut p, c).unwrap();
        }
        let l = p.layer(id).unwrap();
        assert!(l.x.keys.len() == 2, "an even movement needs no keys between: {:?}", l.x.keys);
        for (got, want) in [(l.x.at(2.0), 400.0), (l.y.at(2.0), 100.0), (l.scale.at(2.0), 1.5), (l.x.at(3.9), 500.0)] {
            assert!((got - want).abs() < 0.6, "{got} {want}");
        }
        assert!(l.follows == p.layers[0].id && l.group != 0 && l.group == p.layers[0].group);
        // Turned and mirrored, the clip's own places turn with it.
        let mut clip = p.layers[0].clone();
        (clip.flip_x, clip.rotation.value) = (true, 90.0);
        let ([x, y], _) = on_canvas(&p, &clip, (500.0, 250.0), 0.0, [0.2, 0.5]).unwrap();
        assert!((x - 500.0).abs() < 0.01 && (y - 550.0).abs() < 0.01, "{x} {y}");
        // A clip that was cut meanwhile is left alone.
        p.layers[0].start = 1.0;
        assert!(f.commands(&p).is_none());
    }

    #[test]
    fn the_free_mask_goes_along() {
        let mut p = project();
        let commands = found(&p, None, false).commands(&p).unwrap();
        for c in commands {
            apply(&mut p, c).unwrap();
        }
        let o = p.layers[0].outline.clone().unwrap();
        let first = o.at(1.0)[0];
        assert!((first[0] - 0.2).abs() < 2e-3 && (first[1] - 0.4).abs() < 2e-3 && o.keys.len() == 2, "{first:?}");
    }
}
