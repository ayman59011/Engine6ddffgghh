//! A whole project in one `.motion` file: a zip of the project, the files it uses and its added fonts.
use crate::{current, facts};
use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use studio_core::{Content, Project, MAX_SECONDS, MAX_SIDE};
use studio_render::{fonts, lut, media};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

pub const KIND: &str = "motion";
const PROJECT: &str = "project.json";
/// A project file larger than this is not one of ours.
const MOST_TEXT: u64 = 200_000_000;
const MOST_FILES: usize = 5000;
const DAMAGED: &str = "this project file is damaged";

fn text<E: std::fmt::Display>(e: E) -> String {
    e.to_string()
}

/// The last part of a path, also of one written on the other system.
fn last(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

/// Whether the program reads files of this kind. Nothing else is taken out of a file from elsewhere.
fn is_media(name: &str) -> bool {
    let kind = facts::extension(Path::new(name));
    [media::IMAGES, media::VIDEOS, media::SOUNDS].iter().any(|k| k.contains(&kind.as_str())) || kind == lut::KIND
}

/// A name that is safe in any folder on any system: no folders in it, and none that Windows keeps to itself.
fn is_plain(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or("").trim_end().to_ascii_uppercase();
    let numbered = |s: &str| stem.strip_prefix(s).is_some_and(|n| n.chars().count() == 1);
    let kept = ["CON", "PRN", "AUX", "NUL"].contains(&stem.as_str()) || numbered("COM") || numbered("LPT");
    let bad = |c: char| c.is_control() || r#"/\:*?"<>|"#.contains(c);
    !name.is_empty()
        && name.len() <= 255
        && !name.starts_with('.')
        && !name.ends_with(['.', ' '])
        && !kept
        && !name.contains(bad)
}

fn plain(name: &str) -> String {
    let clean: String = name.chars().map(|c| if is_plain(&format!("a{c}a")) { c } else { '_' }).collect();
    let clean = clean.trim_end_matches(['.', ' ']);
    if is_plain(clean) {
        clean.into()
    } else {
        format!("file_{}", clean.trim_start_matches('.'))
    }
}

/// Gives each file one name of its own inside the packed file.
#[derive(Default)]
struct Names {
    of: HashMap<PathBuf, String>,
    /// In small letters, as Windows does not tell them apart.
    taken: Vec<String>,
}

impl Names {
    fn name(&mut self, file: &Path) -> String {
        if let Some(name) = self.of.get(file) {
            return name.clone();
        }
        let first = plain(last(&file.to_string_lossy()));
        let (stem, kind) = first.rsplit_once('.').unwrap_or((&first, ""));
        let numbered = (2..).map(|n| format!("{stem} {n}.{kind}"));
        let free = |n: &String| !self.taken.contains(&n.to_lowercase());
        let name = std::iter::once(first.clone()).chain(numbered).find(free).unwrap_or_default();
        self.taken.push(name.to_lowercase());
        self.of.insert(file.to_path_buf(), name.clone());
        name
    }
}

/// Names of files that the project uses and that are not where they were.
pub fn missing(p: &Project, base: &Path) -> Vec<String> {
    let mut p = p.clone();
    let mut all: Vec<String> = Vec::new();
    for path in p.paths_mut() {
        let name = last(path).to_string();
        if !base.join(&*path).is_file() && !all.contains(&name) {
            all.push(name);
        }
    }
    all
}

/// Copies while telling how far it got, and stops with an error when asked to.
fn copy(
    from: &mut dyn Read,
    to: &mut dyn Write,
    done: &mut u64,
    total: u64,
    tell: &mut dyn FnMut(f32) -> bool,
) -> Result<u64, String> {
    let mut piece = vec![0; 1 << 20];
    let mut copied = 0;
    loop {
        let n = from.read(&mut piece).map_err(text)?;
        if n == 0 {
            return Ok(copied);
        }
        to.write_all(&piece[..n]).map_err(text)?;
        copied += n as u64;
        *done += n as u64;
        if !tell((*done as f64 / total.max(1) as f64).min(1.0) as f32) {
            return Err("cancelled".into());
        }
    }
}

/// Writes the project with everything it uses to `out`. Files that are missing stay missing in the copy.
/// The file appears only when complete.
pub fn pack(p: &Project, base: &Path, out: &Path, tell: &mut dyn FnMut(f32) -> bool) -> Result<(), String> {
    let part = out.with_extension(format!("part.{KIND}"));
    let result = write(p, base, &part, tell).and_then(|_| fs::rename(&part, out).map_err(text));
    if result.is_err() {
        let _ = fs::remove_file(&part);
    }
    result
}

fn write(p: &Project, base: &Path, part: &Path, tell: &mut dyn FnMut(f32) -> bool) -> Result<(), String> {
    let mut p = p.clone();
    let mut names = Names::default();
    for path in p.paths_mut() {
        *path = format!("media/{}", names.name(&base.join(&*path)));
    }
    let mut files: Vec<(PathBuf, String)> =
        names.of.into_iter().filter(|(f, _)| f.is_file()).map(|(f, name)| (f, format!("media/{name}"))).collect();
    files.sort_by(|a, b| a.1.cmp(&b.1));
    let used: Vec<&str> = p
        .layers
        .iter()
        .filter_map(|l| match &l.content {
            Content::Text { font, .. } => Some(font.as_str()),
            _ => None,
        })
        .collect();
    let mut letters = Names::default();
    for f in fonts::files_of(&used) {
        let name = letters.name(&f);
        files.push((f, format!("fonts/{name}")));
    }
    let total: u64 = files.iter().filter_map(|f| fs::metadata(&f.0).ok()).map(|m| m.len()).sum();

    let mut zip = ZipWriter::new(std::io::BufWriter::new(File::create(part).map_err(text)?));
    let small = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    zip.start_file(PROJECT, small).map_err(text)?;
    zip.write_all(&serde_json::to_vec(&p).map_err(text)?).map_err(text)?;
    let mut done = 0;
    for (file, name) in files {
        let mut source = File::open(&file).map_err(|e| format!("{}: {e}", file.display()))?;
        let long = source.metadata().map_err(text)?.len() >= u32::MAX as u64;
        // Pictures, sound and video are small already.
        let options = SimpleFileOptions::default().compression_method(CompressionMethod::Stored).large_file(long);
        zip.start_file(name, options).map_err(text)?;
        copy(&mut source, &mut zip, &mut done, total, tell)?;
    }
    let mut file = zip.finish().map_err(text)?;
    file.flush().map_err(text)
}

/// Opens a packed file as a project in a new folder of its own in `home`, and returns the project's path.
/// The packed file itself stays as it is. It may come from anyone, so nothing in it is trusted.
pub fn unpack(file: &Path, home: &Path, tell: &mut dyn FnMut(f32) -> bool) -> Result<PathBuf, String> {
    let mut zip = ZipArchive::new(File::open(file).map_err(text)?).map_err(|_| DAMAGED)?;
    let mut p = read_project(&mut zip)?;
    let mut total = 0u64;
    if zip.len() > MOST_FILES {
        return Err(DAMAGED.into());
    }
    let mut inside = Vec::new();
    for i in 0..zip.len() {
        let entry = zip.by_index(i).map_err(|_| DAMAGED)?;
        let name = entry.name().map_err(|_| DAMAGED)?.into_owned();
        let good = match name.split_once('/') {
            _ if name == PROJECT => continue,
            Some(("media", n)) => is_plain(n) && is_media(n),
            Some(("fonts", n)) => is_plain(n) && fonts::is_font(Path::new(n)),
            _ => false,
        };
        if !good || inside.contains(&name.to_lowercase()) {
            return Err(DAMAGED.into());
        }
        total = total.checked_add(entry.size()).ok_or(DAMAGED)?;
        inside.push(name.to_lowercase());
    }
    fs::create_dir_all(home).map_err(text)?;
    // Some room is left for the system itself.
    if fs4::available_space(home).is_ok_and(|free| total.saturating_add(200_000_000) > free) {
        return Err("there is not enough free space on the disk".into());
    }
    // A path to anywhere else on this computer, or on another one, is not followed.
    for path in p.paths_mut() {
        *path = format!("media/{}", plain(last(path)));
    }

    let name = plain(&file.file_stem().unwrap_or_default().to_string_lossy());
    let folder = current::free(&name, |n| home.join(n));
    fs::create_dir(&folder).map_err(text)?;
    let result = take_out(&mut zip, &folder, total, tell).and_then(|_| {
        let path = folder.join(format!("{name}.json"));
        fs::write(&path, serde_json::to_vec_pretty(&p).map_err(text)?).map_err(text)?;
        Ok(path)
    });
    if result.is_err() {
        let _ = fs::remove_dir_all(&folder);
    }
    result
}

fn read_project(zip: &mut ZipArchive<File>) -> Result<Project, String> {
    let mut data = Vec::new();
    let entry = zip.by_name(PROJECT).map_err(|_| DAMAGED)?;
    entry.take(MOST_TEXT + 1).read_to_end(&mut data).map_err(|_| DAMAGED)?;
    let p: Project = serde_json::from_slice(&data).map_err(|_| DAMAGED)?;
    let sides = [p.width, p.height].iter().all(|s| (1..=MAX_SIDE).contains(s));
    if data.len() as u64 > MOST_TEXT || !sides || !(0.0..=MAX_SECONDS).contains(&p.duration) || p.fps == 0 {
        return Err(DAMAGED.into());
    }
    Ok(p)
}

fn take_out(
    zip: &mut ZipArchive<File>,
    folder: &Path,
    total: u64,
    tell: &mut dyn FnMut(f32) -> bool,
) -> Result<(), String> {
    fs::create_dir(folder.join("media")).map_err(text)?;
    fs::create_dir(folder.join("fonts")).map_err(text)?;
    let mut done = 0;
    let mut letters = Vec::new();
    for i in 0..zip.len() {
        let entry = zip.by_index(i).map_err(|_| DAMAGED)?;
        let name = entry.name().map_err(|_| DAMAGED)?.into_owned();
        if name == PROJECT {
            continue;
        }
        let (size, out) = (entry.size(), folder.join(name));
        let mut target = File::create_new(&out).map_err(text)?;
        // No more than it said, which was checked against the free space.
        let copied = copy(&mut entry.take(size + 1), &mut target, &mut done, total, tell).map_err(|e| {
            let stopped = e == "cancelled" || fs4::available_space(folder).is_ok_and(|free| free < 1_000_000);
            if stopped {
                e
            } else {
                DAMAGED.to_string()
            }
        })?;
        if copied != size {
            return Err(DAMAGED.into());
        }
        if fonts::is_font(&out) {
            letters.push(out);
        }
    }
    for f in letters {
        // Without one of its fonts the project still opens, with another font in its place.
        if let Err(e) = fonts::add(&f) {
            crate::report::log(&format!("{}: {e}", f.display()));
        }
    }
    let _ = fs::remove_dir_all(folder.join("fonts"));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn folder(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("studio-pack-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    fn square(file: &Path, color: [u8; 3]) {
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        image::RgbImage::from_pixel(20, 20, image::Rgb(color)).save(file).unwrap();
    }

    fn project(layers: serde_json::Value) -> Project {
        serde_json::from_value(json!({
            "name": "x", "width": 80, "height": 40, "fps": 10, "duration": 1.0, "background": "#000000",
            "layers": layers, "next_id": 9,
        }))
        .unwrap()
    }

    fn zip_of(file: &Path, entries: &[(&str, &[u8])]) {
        let mut zip = ZipWriter::new(File::create(file).unwrap());
        for (name, data) in entries {
            zip.start_file(*name, SimpleFileOptions::default()).unwrap();
            zip.write_all(data).unwrap();
        }
        zip.finish().unwrap();
    }

    fn picture(p: &Project, base: &Path) -> Vec<u8> {
        studio_render::Renderer::new(base).frame(p, 0.0, 1.0).unwrap().take()
    }

    #[test]
    fn a_project_looks_the_same_after_moving_in_one_file() {
        let d = folder("move");
        // Two files with one name, a picture of where the people are, and a colour file.
        square(&d.join("here/a/p.png"), [200, 30, 30]);
        square(&d.join("elsewhere/P.png"), [30, 200, 30]);
        image::GrayImage::from_fn(20, 20, |x, _| image::Luma([if x < 10 { 255 } else { 0 }]))
            .save(d.join("elsewhere/who.png"))
            .unwrap();
        let corners = (0..8).map(|i| format!("{} {} {}\n", i / 4, i / 2 % 2, i % 2));
        fs::write(d.join("elsewhere/swap.cube"), format!("LUT_3D_SIZE 2\n{}", corners.collect::<String>())).unwrap();
        let at = |v: f32| json!({ "value": v });
        let far = |name: &str| d.join("elsewhere").join(name).to_string_lossy().into_owned();
        let mut p = project(json!([
            { "id": 1, "name": "a", "start": 0.0, "end": 1.0, "x": at(20.0), "y": at(20.0),
              "content": { "type": "image", "path": "a/p.png" },
              "effects": [{ "type": "lut", "path": far("swap.cube"), "amount": 1.0 }] },
            { "id": 2, "name": "b", "start": 0.0, "end": 1.0, "x": at(60.0), "y": at(20.0),
              "content": { "type": "image", "path": far("P.png") },
              "cutout": { "path": far("who.png"), "from": 0.0, "to": 0.0, "blur": 0.0, "edge": 0.0 } },
        ]));
        p.media = vec!["a/p.png".into(), "gone.png".into()];
        let before = picture(&p, &d.join("here"));
        assert_eq!(missing(&p, &d.join("here")), ["gone.png"]);

        let file = d.join("رحلة.motion");
        pack(&p, &d.join("here"), &file, &mut |_| true).unwrap();
        fs::remove_dir_all(d.join("here")).unwrap();
        fs::remove_dir_all(d.join("elsewhere")).unwrap();
        let home = d.join("home");
        let first = unpack(&file, &home, &mut |_| true).unwrap();
        let second = unpack(&file, &home, &mut |_| true).unwrap();
        assert_ne!(first, second, "an earlier copy is not written over");
        for path in [&first, &second] {
            assert!(path.ends_with("رحلة.json"), "{path:?}");
            let store = studio_core::Store::open(path).unwrap();
            let copy = store.load().unwrap();
            assert!(picture(&copy, store.dir()) == before, "the picture changed");
            assert_eq!(missing(&copy, store.dir()), ["gone.png"]);
        }
        let _ = fs::remove_dir_all(d);
    }

    #[test]
    fn stopping_leaves_nothing_behind() {
        let d = folder("stop");
        square(&d.join("p.png"), [9, 9, 9]);
        let image = json!([{ "id": 1, "name": "a", "start": 0.0, "end": 1.0,
            "content": { "type": "image", "path": "p.png" } }]);
        let (p, file) = (project(image), d.join("a.motion"));
        assert_eq!(pack(&p, &d, &file, &mut |_| false).unwrap_err(), "cancelled");
        assert_eq!(fs::read_dir(&d).unwrap().count(), 1);
        pack(&p, &d, &file, &mut |_| true).unwrap();
        let home = d.join("home");
        assert_eq!(unpack(&file, &home, &mut |_| false).unwrap_err(), "cancelled");
        assert_eq!(fs::read_dir(&home).unwrap().count(), 0);
        let _ = fs::remove_dir_all(d);
    }

    #[test]
    fn a_file_from_elsewhere_cannot_reach_outside_its_folder() {
        let d = folder("bad");
        let (home, file) = (d.join("home"), d.join("a.motion"));
        let good = serde_json::to_vec(&project(json!([]))).unwrap();
        for name in [
            "../out.png",
            "media/../../out.png",
            "media/a\\..\\out.png",
            "/out.png",
            "C:/out.png",
            "media/con.png",
            "media/run.exe",
            "other/a.png",
            "fonts/a.png",
        ] {
            zip_of(&file, &[(PROJECT, &good), (name, b"x")]);
            assert_eq!(unpack(&file, &home, &mut |_| true).unwrap_err(), DAMAGED, "{name}");
        }
        zip_of(&file, &[("media/a.png", b"x")]);
        assert_eq!(unpack(&file, &home, &mut |_| true).unwrap_err(), DAMAGED);
        fs::write(&file, b"not a zip").unwrap();
        assert_eq!(unpack(&file, &home, &mut |_| true).unwrap_err(), DAMAGED);
        assert!(!d.join("out.png").exists());

        // Paths in the project itself are brought inside too.
        let far = project(json!([{ "id": 1, "name": "a", "start": 0.0, "end": 1.0,
            "content": { "type": "image", "path": "\\\\server\\share\\a.png" } }]));
        zip_of(&file, &[(PROJECT, &serde_json::to_vec(&far).unwrap())]);
        let path = unpack(&file, &home, &mut |_| true).unwrap();
        let mut p = studio_core::Store::open(path).unwrap().load().unwrap();
        assert_eq!(p.paths_mut(), ["media/a.png"]);
        let _ = fs::remove_dir_all(d);
    }

    #[test]
    fn names_are_safe_everywhere() {
        assert_eq!(plain("a:b?.png"), "a_b_.png");
        assert_eq!(plain("صورة 1.jpg"), "صورة 1.jpg");
        for bad in ["..", ".hidden.png", "nul.png", "a.", "", "COM1.png"] {
            assert!(!is_plain(bad) && is_plain(&plain(bad)), "{bad}: {}", plain(bad));
        }
        assert!(is_plain("comic.png") && is_plain("console.png"));
    }
}
