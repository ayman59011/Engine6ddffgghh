//! Pages of a PDF as pages of the project.
use std::ops::Range;
use std::path::Path;
use studio_core::pages::MAX_PAGES;
use studio_core::*;
use studio_render::sheets::{Sheet, Sheets};

pub struct Brought {
    name: String,
    sheets: Vec<Sheet>,
}

/// Makes a picture of each of these pages, counted from 0, in the project's `edited` folder.
pub fn pages(
    p: &Project,
    base: &Path,
    file: &Path,
    pages: Range<usize>,
    tell: &mut dyn FnMut(f32) -> bool,
) -> Result<Brought, String> {
    if p.pages.len() + 1 + pages.len() > MAX_PAGES + empty(p) as usize {
        return Err(format!("a project has at most {MAX_PAGES} pages"));
    }
    let name = file.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    let sheets = Sheets::open(file)?.draw(pages, &base.join("edited"), &name, tell)?;
    Ok(Brought { name, sheets })
}

/// Nothing was made in this project yet.
fn empty(p: &Project) -> bool {
    p.layers.is_empty() && p.pages.is_empty()
}

impl Brought {
    /// Adds the pages after the open one, or in place of an empty project, and opens the first.
    pub fn commands(&self, p: &Project, base: &Path) -> Vec<Command> {
        let mut out = Vec::new();
        // Done on a copy first, as later commands name what earlier ones make.
        let mut copy = p.clone();
        let mut run = |c: Command| {
            let made = apply(&mut copy, c.clone()).ok().flatten();
            out.push(c);
            made.unwrap_or(copy.page)
        };
        let mut first = None;
        let mut fresh = empty(p);
        if fresh {
            run(Command::SetDesign { on: true });
        }
        for (i, sheet) in self.sheets.iter().enumerate() {
            let page = if std::mem::take(&mut fresh) { p.page } else { run(Command::AddPage { name: None }) };
            first.get_or_insert(page);
            let (width, height) = (Some(sheet.size.0), Some(sheet.size.1));
            let background = Some("#ffffff".into());
            run(Command::SetCanvas { name: None, width, height, fps: None, duration: None, background });
            let path = sheet.path.strip_prefix(base).unwrap_or(&sheet.path).to_string_lossy().into_owned();
            let content = Content::Image { path };
            let name = Some(format!("{} {}", self.name, i + 1));
            let layer = LayerSpec { content, name, scale: Some(sheet.scale), ..LayerSpec::default() };
            let id = run(Command::AddLayer { layer });
            run(Command::SetFlags { id, flags: Flags { locked: Some(true), ..Flags::default() } });
        }
        if let Some(id) = first {
            run(Command::OpenPage { id });
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pdf_comes_back_as_the_pages_it_was_made_of() {
        let d = std::env::temp_dir().join(format!("studio-bring-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let mut p = Project { width: 1240, height: 1754, background: "#2040c0".into(), ..Project::default() };
        apply(&mut p, Command::AddPage { name: None }).unwrap();
        (p.width, p.height, p.background) = (1920, 1080, "#c04020".into());
        let text =
            Content::Text { text: "مرحبا".into(), size: 300.0, color: "#ffffff".into(), font: String::new() };
        apply(&mut p, Command::AddLayer { layer: LayerSpec { content: text, ..LayerSpec::default() } }).unwrap();
        let file = d.join("a.pdf");
        studio_render::export_pdf(&p, &d, &p.page_ids(), false, &file, &mut |_| true).unwrap();

        let mut new = Project::default();
        let brought = pages(&new, &d, &file, 0..2, &mut |_| true).unwrap();
        for c in brought.commands(&new.clone(), &d) {
            apply(&mut new, c).unwrap();
        }
        assert_eq!((new.page_ids().len(), new.page_index(), new.design), (2, 0, true));
        for (a, b) in p.page_ids().into_iter().zip(new.page_ids()) {
            let (a, b) = (p.with_page(a).unwrap(), new.with_page(b).unwrap());
            assert_eq!((a.width, a.height), (b.width, b.height));
            assert!(b.layers[0].locked);
            let draw = |p: &Project| studio_render::Renderer::new(&d).frame(p, 0.0, 0.5).unwrap();
            let (a, b) = (draw(&a), draw(&b));
            let off = a.data().iter().zip(b.data()).filter(|(a, b)| a.abs_diff(**b) > 40).count();
            assert!(off < a.data().len() / 200, "{off}");
        }
        // Into a project with something in it, they come after the open page.
        let more = brought.commands(&p, &d);
        let (open, mut q) = (p.page, p.clone());
        more.into_iter().for_each(|c| _ = apply(&mut q, c).unwrap());
        assert_eq!((q.page_ids().len(), q.page_ids()[1], q.page_index()), (4, open, 2));

        let files = || std::fs::read_dir(d.join("edited")).unwrap().count();
        let before = files();
        let mut steps = 0;
        let stop = &mut |_| {
            steps += 1;
            steps < 2
        };
        assert_eq!(pages(&new, &d, &file, 0..2, stop).err().unwrap(), "cancelled");
        assert_eq!(files(), before, "nothing stays of what was stopped");
        assert!(pages(&new, &d, &file, 0..200, &mut |_| true).err().unwrap().contains("at most"));

        // Cut off in the middle, and not a PDF at all.
        let data = std::fs::read(&file).unwrap();
        for (i, data) in [&data[..data.len() / 3], b"hello", b""].into_iter().enumerate() {
            let bad = d.join(format!("bad{i}.pdf"));
            std::fs::write(&bad, data).unwrap();
            let result = pages(&new, &d, &bad, 0..1, &mut |_| true);
            assert!(i == 0 || result.is_err());
        }
        let _ = std::fs::remove_dir_all(d);
    }
}
