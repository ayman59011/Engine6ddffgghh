//! Templates that the user kept: packed projects in a folder of the app, each with a picture beside it.
use crate::{current, pack};
use std::fs;
use std::path::{Path, PathBuf};
use studio_core::{Command, Page, Project};
use studio_render::Renderer;

#[derive(Clone, Debug, PartialEq)]
pub struct Own {
    pub name: String,
    pub file: PathBuf,
    pub picture: PathBuf,
}

fn folder() -> PathBuf {
    current::home().join("templates")
}

/// The newest first.
pub fn list() -> Vec<Own> {
    list_in(&folder())
}

fn list_in(folder: &Path) -> Vec<Own> {
    let files = fs::read_dir(folder).into_iter().flatten().flatten().map(|f| f.path());
    let mut all: Vec<_> = files
        .filter(|f| f.extension().is_some_and(|e| e == pack::KIND))
        .filter_map(|file| {
            let name = file.file_stem()?.to_string_lossy().into_owned();
            // One that is still being written.
            (!name.ends_with(".part")).then_some(())?;
            let changed = fs::metadata(&file).and_then(|m| m.modified()).ok();
            Some((changed, Own { name, picture: file.with_extension("png"), file }))
        })
        .collect();
    all.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.name.cmp(&b.1.name)));
    all.into_iter().map(|a| a.1).collect()
}

/// Keeps every page of the project under this name, or the name with a number if it is taken.
pub fn save(p: &Project, base: &Path, name: &str, tell: &mut dyn FnMut(f32) -> bool) -> Result<(), String> {
    save_in(&folder(), p, base, name, tell)
}

fn save_in(
    folder: &Path,
    p: &Project,
    base: &Path,
    name: &str,
    tell: &mut dyn FnMut(f32) -> bool,
) -> Result<(), String> {
    fs::create_dir_all(folder).map_err(|e| e.to_string())?;
    let name: String = pack::plain(name.trim()).chars().take(60).collect();
    let file = current::free(name.trim_end_matches(['.', ' ']), |n| folder.join(format!("{n}.{}", pack::KIND)));
    let mut p = p.clone();
    // What is only in the library is not part of the design.
    p.media.clear();
    let missing = pack::missing(&p, base);
    if !missing.is_empty() {
        return Err(format!("these files are missing: {}", missing.join(", ")));
    }
    let zoom = 400.0 / p.width.max(p.height) as f32;
    let picture = Renderer::new(base).frame(&p, p.best_moment(), zoom)?;
    pack::pack(&p, base, &file, tell)?;
    // Without it the template still works.
    let _ = picture.save_png(file.with_extension("png"));
    Ok(())
}

pub fn remove(one: &Own) -> Result<(), String> {
    fs::remove_file(&one.file).map_err(|e| e.to_string())?;
    let _ = fs::remove_file(&one.picture);
    Ok(())
}

/// A template whose files are in the project's folder.
pub struct Ready {
    pages: Vec<Page>,
    design: bool,
}

/// Puts the template's files in the project's `edited` folder.
pub fn ready(file: &Path, base: &Path, tell: &mut dyn FnMut(f32) -> bool) -> Result<Ready, String> {
    let made = pack::unpack(file, &base.join("edited"), tell)?;
    let folder = made.parent().ok_or("no folder")?.to_path_buf();
    let data = fs::read(&made).map_err(|e| e.to_string())?;
    let mut p: Project = serde_json::from_slice(&data).map_err(|e| e.to_string())?;
    let _ = fs::remove_file(&made);
    // Left alone unless empty.
    let (media, fonts) = (folder.join("media"), folder.join("fonts"));
    let _ = fs::remove_dir(&fonts);
    let _ = fs::remove_dir(&media);
    let _ = fs::remove_dir(&folder);
    let inside = folder.strip_prefix(base).unwrap_or(&folder).to_string_lossy().replace('\\', "/");
    for path in p.paths_mut() {
        *path = format!("{inside}/{path}");
    }
    let design = p.design;
    Ok(Ready { pages: p.into_pages(), design })
}

impl Ready {
    pub fn commands(self, p: &Project) -> Vec<Command> {
        let empty = p.layers.is_empty() && p.pages.is_empty();
        let kind = (empty && self.design != p.design).then_some(Command::SetDesign { on: self.design });
        kind.into_iter().chain([Command::InsertPages { pages: self.pages }]).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use studio_core::*;

    #[test]
    fn a_kept_template_comes_back_as_it_was_with_its_files() {
        let d = std::env::temp_dir().join(format!("studio-own-{}", std::process::id()));
        let (from, to, kept) = (d.join("from"), d.join("to"), d.join("kept"));
        [&from, &to].into_iter().for_each(|f| fs::create_dir_all(f).unwrap());
        image::RgbImage::from_fn(80, 60, |x, y| image::Rgb([x as u8 * 3, y as u8 * 4, 90]))
            .save(from.join("a.png"))
            .unwrap();
        let mut p =
            Project { width: 400, height: 300, design: true, media: vec!["unused.mp4".into()], ..Project::default() };
        let add = |p: &mut Project, content, x| {
            let layer = LayerSpec { content, x: Some(x), ..LayerSpec::default() };
            apply(p, Command::AddLayer { layer }).unwrap();
        };
        add(&mut p, Content::Image { path: "a.png".into() }, 120.0);
        apply(&mut p, Command::AddPage { name: Some("second".into()) }).unwrap();
        add(&mut p, Content::default(), 200.0);
        let first = p.page_ids()[0];
        apply(&mut p, Command::OpenPage { id: first }).unwrap();

        for _ in 0..2 {
            save_in(&kept, &p, &from, "عرضي: 1", &mut |_| true).unwrap();
        }
        let mut names: Vec<_> = list_in(&kept).into_iter().map(|o| o.name).collect();
        names.sort();
        assert_eq!(names, ["عرضي_ 1", "عرضي_ 1 2"]);
        assert!(list_in(&kept).iter().all(|o| o.picture.is_file()));
        let before = Renderer::new(&from).frame(&p, 0.0, 1.0).unwrap();
        fs::remove_dir_all(&from).unwrap();

        let one = &list_in(&kept)[0];
        let store = Store::open(to.join("p.json")).unwrap();
        let put = || {
            let ready = ready(&one.file, &to, &mut |_| true).unwrap();
            store.edit(ready.commands(&store.load().unwrap())).unwrap().0
        };
        // In place of an empty project, and then after what is there.
        let q = put();
        assert!(q.design && q.page_ids().len() == 2 && q.page_index() == 0);
        assert!(Renderer::new(&to).frame(&q, 0.0, 1.0).unwrap().data() == before.data());
        let q = put();
        assert_eq!((q.page_ids().len(), q.page_index()), (4, 1));
        assert!(Renderer::new(&to).frame(&q, 0.0, 1.0).unwrap().data() == before.data());
        let mut ids: Vec<u64> = q.all_layers().map(|l| l.id).chain(q.page_ids()).collect();
        ids.sort();
        ids.dedup();
        assert!(ids.len() == 8 && ids.iter().all(|id| *id < q.next_id));
        assert_eq!(store.undo().unwrap().page_ids().len(), 2);

        remove(one).unwrap();
        assert!(list_in(&kept).len() == 1 && !one.picture.exists());
        let _ = fs::remove_dir_all(d);
    }
}
