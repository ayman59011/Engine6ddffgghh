//! Depth, tilt and the camera: where each place of a layer is on the canvas.
//! Everything that draws or points at a layer uses this, so that they agree.
use crate::links::Frame;
use crate::model::*;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// A camera that looks at the middle of the canvas until it is moved.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct Camera {
    /// How far it has moved to the right and down, in canvas pixels.
    pub x: Track,
    pub y: Track,
    /// 1 is usual. At 2 it is twice as near, so that near layers grow more than far ones. 0.1 to 10.
    pub zoom: Track,
    /// Degrees around the middle of the canvas, sideways. The right side goes further away.
    pub turn: Track,
    /// Degrees up and down. The top goes further away.
    pub tilt: Track,
    /// Degrees like a clock's hand.
    pub roll: Track,
}

impl Default for Camera {
    fn default() -> Self {
        let none = || Track::fixed(0.0);
        Self { x: none(), y: none(), zoom: Track::fixed(1.0), turn: none(), tilt: none(), roll: none() }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum CameraProp {
    X,
    Y,
    Zoom,
    Turn,
    Tilt,
    Roll,
}

impl CameraProp {
    pub const ALL: [CameraProp; 6] = [Self::X, Self::Y, Self::Zoom, Self::Turn, Self::Tilt, Self::Roll];
}

impl Camera {
    pub fn track(&self, p: CameraProp) -> &Track {
        match p {
            CameraProp::X => &self.x,
            CameraProp::Y => &self.y,
            CameraProp::Zoom => &self.zoom,
            CameraProp::Turn => &self.turn,
            CameraProp::Tilt => &self.tilt,
            CameraProp::Roll => &self.roll,
        }
    }
    pub fn track_mut(&mut self, p: CameraProp) -> &mut Track {
        match p {
            CameraProp::X => &mut self.x,
            CameraProp::Y => &mut self.y,
            CameraProp::Zoom => &mut self.zoom,
            CameraProp::Turn => &mut self.turn,
            CameraProp::Tilt => &mut self.tilt,
            CameraProp::Roll => &mut self.roll,
        }
    }
}

/// How far the camera usually is from layers without depth, in pixels of a canvas of this size.
pub fn distance(width: u32, height: u32) -> f32 {
    width.max(height) as f32 * 1.2
}

/// A layer's place at one moment.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub scale: f32,
    pub rotation: f32,
    pub tilt_x: f32,
    pub tilt_y: f32,
    pub flip: (bool, bool),
}

impl Pose {
    pub fn of(l: &Layer, t: f32) -> Self {
        Self {
            x: l.x.at(t),
            y: l.y.at(t),
            z: l.z.at(t),
            scale: l.scale.at(t) * l.push.scale,
            rotation: l.rotation.at(t) + l.push.turn,
            tilt_x: l.tilt_x.at(t),
            tilt_y: l.tilt_y.at(t),
            flip: (l.flip_x, l.flip_y),
        }
    }
}

pub(crate) type Matrix = [[f64; 3]; 3];

/// Takes places on a layer, in its own pixels from its middle, to the canvas and back.
#[derive(Clone, Copy, Debug)]
pub struct Plane {
    there: Matrix,
    back: Matrix,
}

/// Nothing is shown nearer to the camera than this part of its usual distance.
pub const NEAREST: f64 = 0.05;

fn times(m: &Matrix, v: [f64; 3]) -> [f64; 3] {
    m.map(|r| r[0] * v[0] + r[1] * v[1] + r[2] * v[2])
}

/// Turns a place, or a direction, sideways and then up and down.
pub(crate) fn lean([x, y, z]: [f64; 3], up: f32, side: f32) -> [f64; 3] {
    let (sin, cos) = (side as f64).to_radians().sin_cos();
    let (x, z) = (x * cos - z * sin, x * sin + z * cos);
    let (sin, cos) = (up as f64).to_radians().sin_cos();
    [x, y * cos + z * sin, z * cos - y * sin]
}

impl Plane {
    /// None if the layer is seen exactly from its side.
    pub fn of(p: &Project, l: &Layer, t: f32) -> Option<Self> {
        Self::new(p, l, &Pose::of(l, t), t)
    }

    pub fn new(p: &Project, l: &Layer, pose: &Pose, t: f32) -> Option<Self> {
        let usual = distance(p.width, p.height) as f64;
        let middle = (p.width as f64 / 2.0, p.height as f64 / 2.0);
        let camera = p.camera.as_ref().filter(|_| !l.pinned);
        let see = |c: &Camera, p: CameraProp| c.track(p).at(t);
        let (at, zoom, leaning, roll) = camera.map_or(((0.0, 0.0), 1.0, (0.0, 0.0), 0.0), |c| {
            let at = (see(c, CameraProp::X) as f64, see(c, CameraProp::Y) as f64);
            let zoom = (see(c, CameraProp::Zoom) as f64).clamp(0.05, 20.0);
            (at, zoom, (see(c, CameraProp::Tilt), see(c, CameraProp::Turn)), see(c, CameraProp::Roll))
        });
        let roll = |[x, y, z]: [f64; 3]| {
            let (sin, cos) = (-roll as f64).to_radians().sin_cos();
            [x * cos - y * sin, x * sin + y * cos, z]
        };
        let side = |flip: bool| pose.scale as f64 * if flip { -1.0 } else { 1.0 };
        let (sin, cos) = (pose.rotation as f64).to_radians().sin_cos();
        let (sx, sy) = (side(pose.flip.0), side(pose.flip.1));
        let seen = |v: [f64; 3]| roll(lean(v, leaning.0, leaning.1));
        // What its parents do to it comes before the camera.
        let parents = p.carried(l, t).unwrap_or(Frame::SAME);
        let along = |v: [f64; 3]| seen(parents.turn(lean(v, pose.tilt_x, pose.tilt_y)));
        let (u, v) = (along([sx * cos, sx * sin, 0.0]), along([-sy * sin, sy * cos, 0.0]));
        let [x, y, z] = parents.place([pose.x, pose.y, pose.z].map(f64::from));
        let place = [x - middle.0 - at.0, y - middle.1 - at.1, z];
        let o = seen(place);
        // How many times its usual distance from the camera each place is.
        let far = [u[2] / usual, v[2] / usual, 1.0 / zoom + o[2] / usual];
        let there = [
            [u[0] + middle.0 * far[0], v[0] + middle.0 * far[1], o[0] + middle.0 * far[2]],
            [u[1] + middle.1 * far[0], v[1] + middle.1 * far[1], o[1] + middle.1 * far[2]],
            far,
        ];
        Some(Self { there, back: inverse(&there)? })
    }

    /// The canvas as it lies at the layer's depth, unturned: what its x and y are measured on.
    pub fn ground(p: &Project, l: &Layer, t: f32) -> Option<Self> {
        let z = l.z.at(t);
        let pose =
            Pose { x: 0.0, y: 0.0, z, scale: 1.0, rotation: 0.0, tilt_x: 0.0, tilt_y: 0.0, flip: (false, false) };
        Self::new(p, l, &pose, t)
    }

    /// None if it is behind the camera or too near to it.
    pub fn to_canvas(&self, [u, v]: [f32; 2]) -> Option<[f32; 2]> {
        let [x, y, w] = times(&self.there, [u as f64, v as f64, 1.0]);
        (w > NEAREST).then(|| [(x / w) as f32, (y / w) as f32])
    }

    /// The place on the layer that is seen there, if any. It can lie outside the layer's edges.
    pub fn to_layer(&self, [x, y]: [f32; 2]) -> Option<[f32; 2]> {
        let [u, v, w] = times(&self.back, [x as f64, y as f64, 1.0]);
        (w > 0.0 && w * NEAREST < 1.0).then(|| [(u / w) as f32, (v / w) as f32])
    }

    /// How many canvas pixels one of the layer's pixels takes up there.
    pub fn scale_at(&self, [u, v]: [f32; 2]) -> f32 {
        let m = &self.there;
        let [x, y, w] = times(m, [u as f64, v as f64, 1.0]);
        let (x, y, w) = (x / w, y / w, w.max(NEAREST));
        let change = |i: usize| ((m[0][i] - x * m[2][i]) / w, (m[1][i] - y * m[2][i]) / w);
        let (a, b) = (change(0), change(1));
        (a.0 * b.1 - a.1 * b.0).abs().sqrt() as f32
    }

    /// The same everywhere on the layer, so that it is only moved, scaled and turned or slanted.
    pub fn is_even(&self) -> bool {
        self.there[2][0].abs() < 1e-9 && self.there[2][1].abs() < 1e-9
    }

    /// From the layer to the canvas, as rows.
    pub fn there(&self) -> [[f64; 3]; 3] {
        self.there
    }

    /// From the canvas to the layer. The last of the three, upside down, is how far the place is.
    pub fn back(&self) -> [[f64; 3]; 3] {
        self.back
    }
}

pub(crate) fn inverse(m: &Matrix) -> Option<Matrix> {
    let minor = |r: usize, c: usize| {
        let (a, b) = ((r + 1) % 3, (r + 2) % 3);
        let (d, e) = ((c + 1) % 3, (c + 2) % 3);
        m[a][d] * m[b][e] - m[a][e] * m[b][d]
    };
    let size = (0..3).map(|c| m[0][c] * minor(0, c)).sum::<f64>();
    let whole = size.is_finite() && size.abs() > 1e-9;
    whole.then(|| std::array::from_fn(|r| std::array::from_fn(|c| minor(c, r) / size)))
}

impl Project {
    /// Whether the layer is anywhere but flat on the canvas at some moment.
    pub fn in_space(&self, l: &Layer) -> bool {
        let used = |t: &Track| t.value != 0.0 || !t.keys.is_empty();
        let deep = |l: &Layer| used(&l.z) || used(&l.tilt_x) || used(&l.tilt_y);
        (self.camera.is_some() && !l.pinned) || deep(l) || self.parents(l).into_iter().any(deep)
    }

    /// About how many times as large as usual the nearest part of a layer is seen at most.
    pub fn nearest(&self, l: &Layer) -> f32 {
        let grown = self.grown(l);
        if !self.in_space(l) {
            return grown;
        }
        let all = |t: &Track| t.keys.iter().map(|k| k.v).chain([t.value]).collect::<Vec<f32>>();
        let camera = self.camera.as_ref().filter(|_| !l.pinned);
        let zoom = camera.map_or(1.0, |c| all(&c.zoom).into_iter().fold(0.05, f32::max));
        let leans = |t: &Track| all(t).into_iter().any(|v| v != 0.0);
        let tilted = |l: &Layer| leans(&l.tilt_x) || leans(&l.tilt_y);
        let leaning = tilted(l)
            || self.parents(l).into_iter().any(tilted)
            || camera.is_some_and(|c| leans(&c.turn) || leans(&c.tilt));
        let least = |l: &Layer| all(&l.z).into_iter().fold(f32::MAX, f32::min);
        let above: f32 = self.parents(l).into_iter().map(|q| least(q).min(0.0)).sum();
        let z = (least(l) + above) / distance(self.width, self.height);
        grown * (1.0 / (1.0 / zoom + z).max(0.1)) * if leaning { 1.5 } else { 1.0 }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn near(a: [f32; 2], b: [f32; 2]) -> bool {
        (a[0] - b[0]).abs() < 0.01 && (a[1] - b[1]).abs() < 0.01
    }

    fn layer() -> Layer {
        let mut l = Layer { flip_x: true, ..Layer::default() };
        (l.x.value, l.y.value, l.scale.value, l.rotation.value) = (300.0, 200.0, 2.0, 90.0);
        l
    }

    #[test]
    fn flat_layers_are_where_they_say() {
        let mut p = Project::default();
        let l = layer();
        let plane = Plane::of(&p, &l, 0.0).unwrap();
        // Flipped, then doubled, then turned.
        assert!(near(plane.to_canvas([10.0, 5.0]).unwrap(), [290.0, 180.0]));
        assert!(plane.is_even() && (plane.scale_at([0.0, 0.0]) - 2.0).abs() < 1e-4);
        // A camera that has not moved changes nothing.
        p.camera = Some(Camera::default());
        assert!(near(Plane::of(&p, &l, 0.0).unwrap().to_canvas([10.0, 5.0]).unwrap(), [290.0, 180.0]));
    }

    #[test]
    fn near_layers_move_more_than_far_ones() {
        let mut p = Project::default();
        let far = distance(p.width, p.height);
        let mut l = Layer::default();
        (l.x.value, l.y.value) = (640.0, 360.0);
        let mut camera = Camera::default();
        camera.x.value = 100.0;
        p.camera = Some(camera);
        let mut moved = |z: f32, zoom: f32| {
            l.z.value = z;
            p.camera.as_mut().unwrap().zoom.value = zoom;
            640.0 - Plane::of(&p, &l, 0.0).unwrap().to_canvas([0.0, 0.0]).unwrap()[0]
        };
        assert!((moved(0.0, 1.0) - 100.0).abs() < 0.01);
        assert!((moved(far, 1.0) - 50.0).abs() < 0.01);
        assert!((moved(-far / 2.0, 1.0) - 200.0).abs() < 0.01);
        assert!((moved(0.0, 2.0) - 200.0).abs() < 0.01 && moved(far, 2.0) < 70.0);
        // Pinned to the screen it does not move at all, and behind the camera it is not seen.
        l.pinned = true;
        l.z.value = 0.0;
        assert!(near(Plane::of(&p, &l, 0.0).unwrap().to_canvas([0.0, 0.0]).unwrap(), [640.0, 360.0]));
        l.z.value = -far * 1.5;
        assert!(Plane::of(&p, &l, 0.0).unwrap().to_canvas([0.0, 0.0]).is_none());
    }

    #[test]
    fn places_go_there_and_back() {
        let mut p = Project::default();
        let mut l = layer();
        (l.z.value, l.tilt_x.value, l.tilt_y.value) = (200.0, 30.0, -50.0);
        let mut camera = Camera::default();
        (camera.turn.value, camera.tilt.value, camera.roll.value, camera.zoom.value) = (20.0, -10.0, 15.0, 1.3);
        p.camera = Some(camera);
        let plane = Plane::of(&p, &l, 0.0).unwrap();
        for at in [[0.0, 0.0], [120.0, -80.0], [-150.0, 60.0]] {
            let on = plane.to_canvas(at).unwrap();
            assert!(near(plane.to_layer(on).unwrap(), at), "{at:?}");
        }
        assert!(!plane.is_even());
        // The right side of a layer tilted sideways is further away, so smaller.
        let mut p = Project::default();
        let mut l = Layer::default();
        l.tilt_y.value = 40.0;
        let plane = Plane::of(&p, &l, 0.0).unwrap();
        assert!(plane.scale_at([200.0, 0.0]) < plane.scale_at([-200.0, 0.0]));
        // Seen from its edge there is nothing to see.
        (l.x.value, l.y.value) = (p.width as f32 / 2.0, p.height as f32 / 2.0);
        l.tilt_y.value = 90.0;
        p.camera = None;
        assert!(Plane::of(&p, &l, 0.0).is_none());
    }
}
