//! The layers of a Photoshop file as layers of the project.
use std::path::{Path, PathBuf};
use studio_core::pages::MAX_PAGES;
use studio_core::*;
use studio_render::layered::{self, Lost, Part};

/// Where the layers go and how.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Wish {
    /// The finished picture as one layer.
    pub whole: bool,
    /// Over what is on the open page, in place of a page of their own.
    pub here: bool,
}

struct Piece {
    path: PathBuf,
    part: Part,
}

pub struct Brought {
    name: String,
    size: (u32, u32),
    pieces: Vec<Piece>,
    here: bool,
    pub lost: Lost,
    /// The layers were wanted but could not be used.
    pub flat: bool,
}

/// Saves each layer as a picture in the project's `edited` folder.
pub fn open(
    p: &Project,
    base: &Path,
    file: &Path,
    wish: Wish,
    tell: &mut dyn FnMut(f32) -> bool,
) -> Result<Brought, String> {
    let empty = p.layers.is_empty() && p.pages.is_empty();
    if !wish.here && !empty && p.pages.len() + 1 >= MAX_PAGES {
        return Err(format!("a project has at most {MAX_PAGES} pages"));
    }
    tell(0.0);
    let found = layered::read(file, wish.whole)?;
    let name = file.file_stem().unwrap_or_default().to_string_lossy().trim().to_string();
    let edited = base.join("edited");
    let numbered = |n: u32| edited.join(if n == 1 { name.clone() } else { format!("{name} ({n})") });
    let folder = (1..).map(numbered).find(|f| !f.exists()).ok_or("no free name")?;
    std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
    let count = found.parts.len().max(1);
    let mut pieces = Vec::new();
    let save = || -> Result<(), String> {
        for (i, mut part) in found.parts.into_iter().enumerate() {
            if !tell(0.3 + 0.7 * i as f32 / count as f32) {
                return Err("cancelled".into());
            }
            let path = folder.join(format!("{}.png", i + 1));
            part.picture.save(&path).map_err(|e| e.to_string())?;
            // Only its size is needed from here on.
            let (w, h) = part.picture.dimensions();
            part.at = (part.at.0 * 2 + w as i32, part.at.1 * 2 + h as i32);
            part.picture = Default::default();
            pieces.push(Piece { path, part });
        }
        Ok(())
    };
    if let Err(e) = save() {
        let _ = std::fs::remove_dir_all(&folder);
        return Err(e);
    }
    let flat = found.flat && !wish.whole;
    Ok(Brought { name, size: found.size, pieces, here: wish.here, lost: found.lost, flat })
}

impl Brought {
    pub fn count(&self) -> usize {
        self.pieces.len()
    }

    /// Adds the layers to a new page of the same size, or over the open one between these times.
    pub fn commands(&self, p: &Project, base: &Path, (start, end): (f32, f32)) -> Vec<Command> {
        let mut out = Vec::new();
        // Done on a copy first, as later commands name what earlier ones make.
        let mut copy = p.clone();
        let mut run = |c: Command| {
            let made = apply(&mut copy, c.clone()).ok().flatten();
            out.push(c);
            made.unwrap_or(copy.page)
        };
        let (w, h) = (self.size.0 as f32, self.size.1 as f32);
        let (k, corner, times) = if self.here {
            let k = (p.width as f32 / w).min(p.height as f32 / h);
            (k, [(p.width as f32 - w * k) / 2.0, (p.height as f32 - h * k) / 2.0], (Some(start), Some(end)))
        } else {
            if p.layers.is_empty() && p.pages.is_empty() {
                run(Command::SetDesign { on: true });
            } else {
                run(Command::AddPage { name: Some(self.name.clone()) });
            }
            let k = (MAX_SIDE as f32 / w.max(h)).min(1.0);
            // Videos need even sides, and a canvas is not smaller than this.
            let side = |v: f32| ((((v * k / 2.0).round() * 2.0) as u32).max(16)).min(MAX_SIDE);
            let (width, height) = (Some(side(w)), Some(side(h)));
            let background = Some("#ffffff".into());
            run(Command::SetCanvas { name: None, width, height, fps: None, duration: None, background });
            (k, [0.0; 2], (None, None))
        };
        let mut folders: Vec<Vec<u64>> = Vec::new();
        for Piece { path, part } in &self.pieces {
            let path = path.strip_prefix(base).unwrap_or(path).to_string_lossy().into_owned();
            let layer = LayerSpec {
                content: Content::Image { path },
                name: Some(if part.name.is_empty() { self.name.clone() } else { part.name.clone() }),
                start: times.0,
                end: times.1,
                x: Some(corner[0] + part.at.0 as f32 / 2.0 * k),
                y: Some(corner[1] + part.at.1 as f32 / 2.0 * k),
                scale: Some(k),
                track: None,
            };
            let id = run(Command::AddLayer { layer });
            if part.opacity < 1.0 {
                run(Command::Set { id, prop: Prop::Opacity, value: part.opacity });
            }
            if part.blend != Blend::Normal || !part.visible {
                let (blend, visible) = (Some(part.blend), Some(part.visible));
                run(Command::UpdateLayer { id, name: None, content: None, start: None, end: None, visible, blend });
            }
            if part.folder > 0 {
                folders.resize(folders.len().max(part.folder), Vec::new());
                folders[part.folder - 1].push(id);
            }
        }
        for ids in folders.into_iter().filter(|f| f.len() > 1) {
            run(Command::Group { ids, on: true });
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A file with two layers of one colour: one in a folder, half seen and half outside, and one below it.
    fn sample() -> Vec<u8> {
        fn long(v: &[u8]) -> Vec<u8> {
            [&(v.len() as u32).to_be_bytes()[..], v].concat()
        }
        let record = |place: [i32; 4], name: &str, blend: &[u8], opacity: u8, fold: Option<u32>| {
            let pixels = ((place[2] - place[0]) * (place[3] - place[1])) as u32;
            let mut r: Vec<u8> = place.iter().flat_map(|v| v.to_be_bytes()).collect();
            r.extend(4u16.to_be_bytes());
            for id in [-1i16, 0, 1, 2] {
                r.extend(id.to_be_bytes());
                r.extend((pixels + 2).to_be_bytes());
            }
            r.extend(b"8BIM");
            r.extend(blend);
            r.extend([opacity, 0, 0, 0]);
            let mut more = [long(&[]), long(&[]), vec![0; 4]].concat();
            let units: Vec<u8> = name.encode_utf16().flat_map(u16::to_be_bytes).collect();
            let named = [(name.encode_utf16().count() as u32).to_be_bytes().to_vec(), units].concat();
            more.extend([&b"8BIMluni"[..], &long(&named)].concat());
            more.resize(more.len().next_multiple_of(4), 0);
            if let Some(kind) = fold {
                more.extend([&b"8BIMlsct"[..], &long(&kind.to_be_bytes())].concat());
            }
            r.extend(long(&more));
            r
        };
        let plane = |n: usize, v: u8| [vec![0, 0], vec![v; n]].concat();
        let mut layers = 4i16.to_be_bytes().to_vec();
        layers.extend(record([0, 0, 30, 40], "خلفية", b"norm", 255, None));
        layers.extend(record([0; 4], "</Layer group>", b"norm", 255, Some(3)));
        layers.extend(record([10, 30, 20, 50], "Red", b"mul ", 128, None));
        layers.extend(record([0; 4], "Folder", b"pass", 255, Some(1)));
        for (n, color) in [(1200, [255, 0, 0, 255]), (0, [0; 4]), (200, [255, 255, 0, 0]), (0, [0; 4])] {
            color.into_iter().for_each(|v| layers.extend(plane(n, v)));
        }
        let mut file = b"8BPS\x00\x01\0\0\0\0\0\0\x00\x03".to_vec();
        file.extend([30u32, 40].into_iter().flat_map(u32::to_be_bytes));
        file.extend([0, 8, 0, 3]);
        file.extend([long(&[]), long(&[]), long(&long(&layers))].concat());
        file.extend([vec![0, 0], vec![9; 3600]].concat());
        file
    }

    #[test]
    fn layers_come_in_their_places_and_strange_files_are_told() {
        let d = std::env::temp_dir().join(format!("studio-psd-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let (file, data) = (d.join("my design.psd"), sample());
        std::fs::write(&file, &data).unwrap();
        let mut p = Project::default();
        let wish = Wish { whole: false, here: false };
        let brought = open(&p, &d, &file, wish, &mut |_| true).unwrap();
        for c in brought.commands(&p, &d, (0.0, 5.0)) {
            apply(&mut p, c).unwrap();
        }
        assert!((p.width, p.height, p.layers.len(), brought.flat) == (40, 30, 2, false));
        let red = &p.layers[1];
        assert_eq!((red.name.as_str(), red.blend, red.x.value, red.y.value), ("Red", Blend::Multiply, 40.0, 15.0));
        assert!((red.opacity.value - 0.5).abs() < 0.01 && p.layers[0].name == "خلفية");
        // Blue below, and red times blue, which is black, half over it.
        let frame = studio_render::Renderer::new(&d).frame(&p, 0.0, 1.0).unwrap();
        let at = |x, y| frame.pixel(x, y).map(|c| [c.red(), c.green(), c.blue()]).unwrap();
        assert_eq!(at(5, 5), [0, 0, 255]);
        assert!(at(35, 15)[2].abs_diff(127) < 3, "{:?}", at(35, 15));

        // Over the open page, as large as it allows.
        let wish = Wish { whole: true, here: true };
        let brought = open(&p, &d, &file, wish, &mut |_| true).unwrap();
        p.width = 400;
        let before = p.layers.len();
        for c in brought.commands(&p, &d, (0.0, 3.0)) {
            apply(&mut p, c).unwrap();
        }
        let one = p.layers.last().unwrap();
        assert_eq!((p.layers.len(), one.x.value, one.y.value, one.scale.value), (before + 1, 200.0, 15.0, 1.0));

        // Cut anywhere, or changed anywhere, it is read or refused, without a crash.
        let strange = d.join("strange.psd");
        for i in 0..data.len() {
            if i < 1200 || i % 97 == 0 {
                std::fs::write(&strange, &data[..i]).unwrap();
                let cut = layered::read(&strange, false);
                assert!(i > 26 || cut.is_err());
                let mut other = data.clone();
                other[i] ^= 0xff;
                std::fs::write(&strange, &other).unwrap();
                let _ = layered::read(&strange, i % 2 == 0);
            }
        }
        let folders = || std::fs::read_dir(d.join("edited")).unwrap().count();
        let before = folders();
        assert!(open(&p, &d, &file, wish, &mut |k| k < 0.1).is_err());
        assert_eq!(folders(), before);
        let _ = std::fs::remove_dir_all(d);
    }
}
