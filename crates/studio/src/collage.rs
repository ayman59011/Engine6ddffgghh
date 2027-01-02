//! Pictures and videos side by side, each filling a place of its own. They stay ordinary layers: a place is
//! only their crop, size and position, so everything can still be changed by hand.
use crate::facts::{self, Facts};
use std::path::Path;
use studio_core::*;

/// A place as fractions of the canvas: left, top, width and height.
pub type Cell = [f32; 4];
pub const MOST: usize = 9;

/// Lines one below another, or beside each other, each with its share and how many places are in it.
fn lines(across: bool, all: &[(f32, usize)]) -> Vec<Cell> {
    let whole: f32 = all.iter().map(|l| l.0).sum();
    let mut from = 0.0;
    let mut out = Vec::new();
    for (share, count) in all {
        let size = share / whole;
        for i in 0..*count {
            let (at, part) = (i as f32 / *count as f32, 1.0 / *count as f32);
            out.push(if across { [at, from, part, size] } else { [from, at, size, part] });
        }
        from += size;
    }
    out
}

/// The arrangements for so many pictures.
pub fn layouts(count: usize) -> Vec<Vec<Cell>> {
    let rows = |all: &[(f32, usize)]| lines(true, all);
    let columns = |all: &[(f32, usize)]| lines(false, all);
    match count {
        2 => vec![columns(&[(1.0, 1), (1.0, 1)]), rows(&[(1.0, 1), (1.0, 1)]), columns(&[(2.0, 1), (1.0, 1)])],
        3 => vec![
            columns(&[(3.0, 1), (2.0, 2)]),
            rows(&[(3.0, 1), (2.0, 2)]),
            columns(&[(1.0, 1), (1.0, 1), (1.0, 1)]),
            rows(&[(1.0, 1), (1.0, 1), (1.0, 1)]),
        ],
        4 => vec![rows(&[(1.0, 2), (1.0, 2)]), columns(&[(2.0, 1), (1.0, 3)]), rows(&[(2.0, 1), (1.0, 3)])],
        5 => {
            vec![rows(&[(3.0, 2), (2.0, 3)]), columns(&[(3.0, 2), (2.0, 3)]), columns(&[(1.0, 2), (1.6, 1), (1.0, 2)])]
        }
        6 => {
            let t = 1.0 / 3.0;
            let side = [[2.0 * t, 0.0, t, t], [2.0 * t, t, t, t]];
            let below = [0.0, t, 2.0 * t].map(|x| [x, 2.0 * t, t, t]);
            let large = std::iter::once([0.0, 0.0, 2.0 * t, 2.0 * t]).chain(side).chain(below).collect();
            vec![large, rows(&[(1.0, 3), (1.0, 3)]), rows(&[(1.0, 2), (1.0, 2), (1.0, 2)])]
        }
        7 => vec![
            rows(&[(1.0, 2), (1.0, 3), (1.0, 2)]),
            columns(&[(1.0, 2), (1.0, 3), (1.0, 2)]),
            rows(&[(1.0, 3), (1.6, 1), (1.0, 3)]),
        ],
        8 => vec![
            rows(&[(1.0, 3), (1.0, 2), (1.0, 3)]),
            columns(&[(1.0, 3), (1.0, 2), (1.0, 3)]),
            rows(&[(1.0, 4), (1.0, 4)]),
        ],
        9 => vec![
            rows(&[(1.0, 3), (1.0, 3), (1.0, 3)]),
            rows(&[(1.4, 2), (1.0, 3), (0.8, 4)]),
            rows(&[(1.0, 4), (1.6, 1), (1.0, 4)]),
        ],
        _ => Vec::new(),
    }
}

/// A place on the canvas in pixels, with `gap` around it.
pub fn place(c: Cell, (w, h): (f32, f32), gap: f32) -> Cell {
    let (w, h) = (w - gap, h - gap);
    [gap + c[0] * w, gap + c[1] * h, (c[2] * w - gap).max(2.0), (c[3] * h - gap).max(2.0)]
}

pub fn file(l: &Layer) -> Option<&str> {
    match &l.content {
        Content::Image { path } | Content::Video { path, .. } => Some(path),
        _ => None,
    }
}

/// Where a layer is now, before any turn.
pub fn now(l: &Layer, f: Facts, t: f32) -> Cell {
    let (k, c) = (l.scale.at(t), l.crop);
    let w = f.width as f32 * (1.0 - c.left - c.right) * k;
    let h = f.height as f32 * (1.0 - c.top - c.bottom) * k;
    [l.x.at(t) - w / 2.0, l.y.at(t) - h / 2.0, w, h]
}

/// Makes a layer fill this place without changing its shape. `round` is the radius of its corners.
pub fn fill(l: &Layer, f: Facts, [x, y, w, h]: Cell, round: f32) -> Vec<Command> {
    let (fw, fh) = (f.width.max(1) as f32, f.height.max(1) as f32);
    let scale = (w / fw).max(h / fh);
    // Both sides of the picture that is left out are as large as before against each other.
    let sides = |seen: f32, before: f32, after: f32| {
        let out = (1.0 - seen).clamp(0.0, 0.95);
        let share = if before + after > 1e-4 { before / (before + after) } else { 0.5 };
        (out * share, out * (1.0 - share))
    };
    let (left, right) = sides(w / scale / fw, l.crop.left, l.crop.right);
    let (top, bottom) = sides(h / scale / fh, l.crop.top, l.crop.bottom);
    let id = l.id;
    let crop = Some(Crop { left, top, right, bottom });
    let mut out = vec![Command::SetClip { id, speed: None, crop, fade_in: None, fade_out: None }];
    for (prop, value) in [(Prop::X, x + w / 2.0), (Prop::Y, y + h / 2.0), (Prop::Scale, scale), (Prop::Rotation, 0.0)] {
        out.push(Command::Set { id, prop, value });
    }
    let whole = |m: &Mask| m.shape == MaskShape::Rect && m.width == 1.0 && m.height == 1.0;
    // A mask that the user made stays.
    if l.mask.as_ref().is_none_or(whole) && (round > 0.0 || l.mask.is_some()) {
        let radius = round.min(w.min(h) / 2.0) / scale;
        let mask = (round > 0.0).then(|| Mask { width: 1.0, height: 1.0, radius, ..Mask::default() });
        out.push(Command::SetMask { id, mask });
    }
    out
}

/// Lays these layers out. `gap` and `round` are parts of the shorter side of the canvas.
pub fn arrange(
    p: &Project,
    base: &Path,
    ids: &[u64],
    layout: usize,
    gap: f32,
    round: f32,
) -> Result<Vec<Command>, String> {
    let all = layouts(ids.len());
    let cells = all.get(layout % all.len().max(1)).ok_or("a collage has 2 to 9 pictures")?;
    let (w, h) = (p.width as f32, p.height as f32);
    let side = w.min(h);
    let mut out = Vec::new();
    for (id, cell) in ids.iter().zip(cells) {
        let l = p.layer(*id).ok_or_else(|| format!("no layer with id {id}"))?;
        let path = file(l).ok_or("a collage is made of pictures and videos")?;
        let facts = facts::read(&base.join(path))?;
        out.extend(fill(l, facts, place(*cell, (w, h), gap.clamp(0.0, 0.1) * side), round.clamp(0.0, 0.5) * side));
    }
    Ok(out)
}

/// Which arrangement these places are, and which of them fills each of its cells.
pub fn known(now: &[Cell], (w, h): (f32, f32)) -> Option<(usize, Vec<usize>)> {
    let apart = |a: &Cell, b: &Cell| {
        let [x, y, aw, ah] = [a[0] / w, a[1] / h, a[2] / w, a[3] / h];
        let middle = (x + aw / 2.0 - b[0] - b[2] / 2.0).abs() + (y + ah / 2.0 - b[1] - b[3] / 2.0).abs();
        middle + ((aw - b[2]).abs() + (ah - b[3]).abs()) / 2.0
    };
    let mut best: Option<(f32, usize, Vec<usize>)> = None;
    for (i, cells) in layouts(now.len()).iter().enumerate() {
        let near = |c: &Cell| (0..now.len()).min_by(|a, b| apart(&now[*a], c).total_cmp(&apart(&now[*b], c)));
        let order: Vec<usize> = cells.iter().filter_map(near).collect();
        if (0..now.len()).any(|n| !order.contains(&n)) {
            continue;
        }
        let far = cells.iter().zip(&order).map(|(c, n)| apart(&now[*n], c)).fold(0.0, f32::max);
        if far < 0.2 && best.as_ref().is_none_or(|b| far < b.0) {
            best = Some((far, i, order));
        }
    }
    best.map(|(_, i, order)| (i, order))
}

/// Adds these files as layers of one group, laid out.
pub fn add(
    p: &Project,
    base: &Path,
    paths: &[String],
    (start, end): (f32, f32),
    gap: f32,
    round: f32,
) -> Result<Vec<Command>, String> {
    // Done on a copy, as later commands name what earlier ones make.
    let mut copy = p.clone();
    let mut out = Vec::new();
    let mut ids = Vec::new();
    for path in paths {
        let picture = facts::read(&base.join(path))?.seconds <= 0.0;
        let path = path.clone();
        let content = if picture { Content::Image { path } } else { Content::Video { path, offset: 0.0, volume: 1.0 } };
        let layer = LayerSpec { content, start: Some(start), end: Some(end), ..LayerSpec::default() };
        let command = Command::AddLayer { layer };
        ids.extend(apply(&mut copy, command.clone())?);
        out.push(command);
    }
    out.extend(arrange(&copy, base, &ids, 0, gap, round)?);
    out.push(Command::Group { ids, on: true });
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn places_fill_the_canvas_without_covering_each_other() {
        let mut all = 0;
        for n in 2..=MOST {
            for cells in layouts(n) {
                all += 1;
                assert_eq!(cells.len(), n);
                let area: f32 = cells.iter().map(|c| c[2] * c[3]).sum();
                assert!((area - 1.0).abs() < 1e-4, "{n}: {area}");
                for (i, a) in cells.iter().enumerate() {
                    assert!(a[0] >= 0.0 && a[1] >= 0.0 && a[0] + a[2] < 1.0001 && a[1] + a[3] < 1.0001);
                    for b in &cells[i + 1..] {
                        let over = |i: usize| (a[i] + a[i + 2]).min(b[i + 0] + b[i + 2]) - a[i].max(b[i]);
                        assert!(over(0) < 1e-4 || over(1) < 1e-4);
                    }
                }
            }
        }
        assert!(all >= 12 && layouts(1).is_empty() && layouts(10).is_empty());
    }

    #[test]
    fn an_arrangement_is_known_again_by_its_places() {
        let size = (1280.0, 720.0);
        for n in 2..=MOST {
            for (i, cells) in layouts(n).iter().enumerate() {
                for gap in [0.0, 11.0, 72.0] {
                    let mut now: Vec<Cell> = cells.iter().map(|c| place(*c, size, gap)).collect();
                    now.swap(0, n - 1);
                    let (layout, order) = known(&now, size).unwrap_or_else(|| panic!("{n} {i} {gap}"));
                    assert!(layout == i && order[0] == n - 1 && order[n - 1] == 0, "{n} {i} {gap}");
                }
            }
        }
        assert!(known(&[[0.0, 0.0, 1280.0, 720.0]; 3], size).is_none());
    }

    #[test]
    fn pictures_fill_their_places_and_trade_them() {
        let d = std::env::temp_dir().join(format!("studio-collage-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let shades = [[250u8, 10, 10], [10, 250, 10], [10, 10, 250]];
        let names: Vec<String> = (0..3).map(|i| format!("{i}.png")).collect();
        for (i, (w, h)) in [(300, 100), (90, 400), (200, 200)].into_iter().enumerate() {
            image::RgbImage::from_pixel(w, h, image::Rgb(shades[i])).save(d.join(&names[i])).unwrap();
        }
        let mut p = Project { width: 600, height: 400, background: "#ffffff".into(), ..Project::default() };
        for c in add(&p, &d, &names, (0.0, 5.0), 0.05, 0.1).unwrap() {
            apply(&mut p, c).unwrap();
        }
        assert!(p.layers.len() == 3 && p.layers.iter().all(|l| l.group != 0 && l.group == p.layers[0].group));
        let cells: Vec<Cell> = layouts(3)[0].iter().map(|c| place(*c, (600.0, 400.0), 20.0)).collect();
        let check = |p: &Project, order: [usize; 3]| {
            let frame = studio_render::Renderer::new(&d).frame(p, 1.0, 1.0).unwrap();
            let at = |x: f32, y: f32| {
                let c = frame.pixel(x as u32, y as u32).unwrap();
                [c.red(), c.green(), c.blue()]
            };
            for (i, [x, y, w, h]) in order.into_iter().zip(&cells) {
                for (fx, fy) in [(0.5, 0.5), (0.02, 0.5), (0.98, 0.5), (0.5, 0.02), (0.5, 0.98)] {
                    assert_eq!(at(x + w * fx, y + h * fy), shades[i], "{i} at {fx} {fy}");
                }
                // Round corners, and the gap.
                assert_eq!(at(x + 3.0, y + 3.0), [255; 3]);
                assert_eq!(at(x - 10.0, y + h / 2.0), [255; 3]);
            }
        };
        check(&p, [0, 1, 2]);
        let of = |i: usize| (&p.layers[i], facts::read(&d.join(&names[i])).unwrap());
        let ((a, fa), (b, fb)) = (of(0), of(2));
        let trade: Vec<Command> =
            fill(a, fa, now(b, fb, 1.0), 40.0).into_iter().chain(fill(b, fb, now(a, fa, 1.0), 40.0)).collect();
        for c in trade {
            apply(&mut p, c).unwrap();
        }
        check(&p, [2, 1, 0]);
        let _ = std::fs::remove_dir_all(d);
    }
}
