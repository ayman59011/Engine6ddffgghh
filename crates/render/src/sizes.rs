//! The same project in other picture sizes.
use crate::{export, Options, Renderer};
use std::path::{Path, PathBuf};
use studio_core::*;

/// Layers that cover the whole canvas for as long as they show, or just fit inside it, with their natural size.
pub type Covering = Vec<(u64, (f32, f32))>;

/// Whether a picture of this size covers a canvas at every moment that matters, when everything is
/// drawn `k` times as large around the middle of the canvas. `slack` is how many pixels may be missing.
fn covers(p: &Project, l: &Layer, (pw, ph): (f32, f32), new: (f32, f32), k: f32, slack: f32) -> bool {
    let old = (p.width as f32, p.height as f32);
    let camera = p.camera.iter().flat_map(|c| CameraProp::ALL.map(|prop| c.track(prop)));
    let tracks = [&l.x, &l.y, &l.scale, &l.rotation, &l.z, &l.tilt_x, &l.tilt_y].into_iter().chain(camera);
    let keys = tracks.flat_map(|t| t.keys.iter().map(|k| k.t)).filter(|t| *t > l.start && *t < l.end);
    // Halfway between two keys a turning picture can be at its narrowest.
    let mut times: Vec<f32> = [l.start, l.end].into_iter().chain(keys).collect();
    times.sort_by(f32::total_cmp);
    let middles: Vec<f32> = times.windows(2).map(|w| (w[0] + w[1]) / 2.0).collect();
    times.extend(middles);
    times.into_iter().all(|t| {
        let Some(plane) = Plane::of(p, l, t) else { return false };
        [(-0.5, -0.5), (0.5, -0.5), (-0.5, 0.5), (0.5, 0.5)].iter().all(|(a, b)| {
            let corner = [old.0 / 2.0 + a * new.0 / k, old.1 / 2.0 + b * new.1 / k];
            plane.to_layer(corner).is_some_and(|at| {
                let slack = slack / (plane.scale_at(at) * k).max(1e-4);
                at[0].abs() <= pw / 2.0 + slack && at[1].abs() <= ph / 2.0 + slack
            })
        })
    })
}

/// How many times as large a still picture in the middle of a canvas can be and stay inside it.
fn room(p: &Project, l: &Layer, (pw, ph): (f32, f32), new: (f32, f32)) -> Option<f32> {
    let old = (p.width as f32, p.height as f32);
    let still = [&l.x, &l.y, &l.scale, &l.rotation].iter().all(|t| t.keys.is_empty());
    let middle = (l.x.value - old.0 / 2.0).abs() < 2.0 && (l.y.value - old.1 / 2.0).abs() < 2.0;
    let size = l.scale.value.abs();
    (!p.in_space(l) && still && middle && l.rotation.value == 0.0 && size > 0.0)
        .then(|| (new.0 / (pw * size)).min(new.1 / (ph * size)))
}

impl Renderer {
    /// Finds the videos, pictures and plain backgrounds that cover the whole canvas or just fit inside it.
    pub fn covering(&mut self, p: &Project) -> Result<Covering, String> {
        let canvas = (p.width as f32, p.height as f32);
        let mut found = Vec::new();
        // What goes along with another layer is placed by that one.
        for l in p.layers.iter().filter(|l| l.visible && l.mask.is_none() && l.parent.is_none()) {
            if !matches!(
                l.content,
                Content::Video { .. } | Content::Image { .. } | Content::Rect { .. } | Content::Particles(_)
            ) {
                continue;
            }
            // A smaller picture is enough to know the size, give or take a pixel.
            let Some((_, size, _)) = self.look(p, l, l.start, 0.5)? else { continue };
            let picture = !matches!(l.content, Content::Rect { .. } | Content::Particles(_));
            let fits = picture && room(p, l, size, canvas).is_some_and(|k| (k - 1.0).abs() < 0.01);
            if fits || covers(p, l, size, canvas, 1.0, 2.0) {
                found.push((l.id, size));
            }
        }
        Ok(found)
    }
}

/// A copy of the project for a canvas of this size. Everything stays inside it, except that the
/// `covering` layers keep covering it, or reaching its edges.
pub fn resized(p: &Project, (width, height): (u32, u32), covering: &Covering) -> Result<Project, String> {
    let mut out = p.clone();
    apply(&mut out, Command::Resize { width, height })?;
    let (old, new) = ((p.width as f32, p.height as f32), (width as f32, height as f32));
    let (x, y) = (new.0 / old.0, new.1 / old.1);
    for (id, size) in covering {
        let (Some(from), Some(to)) = (p.layer(*id), out.layers.iter_mut().find(|l| l.id == *id)) else { continue };
        let inside = if covers(p, from, *size, old, 1.0, 2.0) { None } else { room(p, from, *size, new) };
        let k = inside.unwrap_or_else(|| {
            // Only as large as it must be to cover the canvas, so that little is cut off.
            let (mut low, mut high) = (x.min(y), x.max(y));
            for _ in 0..20 {
                let middle = (low + high) / 2.0;
                if covers(p, from, *size, new, middle, -1.0) {
                    high = middle;
                } else {
                    low = middle;
                }
            }
            high
        });
        let each = |track: &mut Track, from: &Track, f: &dyn Fn(f32) -> f32| {
            track.value = f(from.value);
            track.keys.iter_mut().zip(&from.keys).for_each(|(key, from)| key.v = f(from.v));
        };
        each(&mut to.x, &from.x, &|v| new.0 / 2.0 + (v - old.0 / 2.0) * k);
        each(&mut to.y, &from.y, &|v| new.1 / 2.0 + (v - old.1 / 2.0) * k);
        each(&mut to.scale, &from.scale, &|v| v * k);
        for child in &mut out.layers {
            let before = p.layer(child.id).and_then(|l| l.parent.clone()).filter(|q| q.layer == *id);
            if let (Some(link), Some(mut before)) = (&mut child.parent, before) {
                before.moves([old.0, old.1], [new.0, new.1], k, 1.0);
                before.rest[11] = link.rest[11];
                *link = before;
            }
        }
    }
    Ok(out)
}

/// Exports the project once for each size, one after another. `fill` lets what covered the canvas
/// cover the others too. Files that were finished before an error or a cancel stay.
pub fn export_sizes(
    p: &Project,
    base: &Path,
    files: &[(PathBuf, (u32, u32))],
    fill: bool,
    options: Options,
    progress: &mut dyn FnMut(f32) -> bool,
) -> Result<(), String> {
    let covering = if fill { Renderer::new(base).covering(p)? } else { Vec::new() };
    // A size that cannot be used is reported before any file is written.
    let projects: Vec<Project> = files.iter().map(|f| resized(p, f.1, &covering)).collect::<Result<_, _>>()?;
    for (i, ((out, _), project)) in files.iter().zip(&projects).enumerate() {
        let part = |done: f32| (i as f32 + done) / files.len() as f32;
        if !progress(part(0.0)) {
            return Err("cancelled".into());
        }
        export(project, base, out, options, &mut |done| progress(part(done)))?;
    }
    Ok(())
}
