//! Fonts that the user added, kept in one folder for every project.
use cosmic_text::fontdb::Database;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::SystemTime;

static FOLDER: OnceLock<PathBuf> = OnceLock::new();

/// Names the folder of added fonts, once, when the program starts.
pub fn keep_in(folder: PathBuf) {
    let _ = FOLDER.set(folder);
}

pub(crate) fn files() -> Vec<PathBuf> {
    let Some(entries) = FOLDER.get().and_then(|f| std::fs::read_dir(f).ok()) else { return Vec::new() };
    let mut all: Vec<PathBuf> = entries.flatten().map(|e| e.path()).filter(|p| is_font(p)).collect();
    all.sort();
    all
}

pub const KINDS: [&str; 4] = ["ttf", "otf", "ttc", "otc"];

pub fn is_font(path: &Path) -> bool {
    path.extension().is_some_and(|e| KINDS.contains(&e.to_string_lossy().to_ascii_lowercase().as_str()))
}

fn families(db: &Database) -> Vec<String> {
    let mut all: Vec<String> = db.faces().filter_map(|f| f.families.first().map(|n| n.0.clone())).collect();
    all.sort();
    all.dedup();
    all
}

/// Copies a font file to the folder and returns its family name.
pub fn add(file: &Path) -> Result<String, String> {
    let folder = FOLDER.get().ok_or("there is no folder for fonts")?;
    let size = std::fs::metadata(file).map_err(|e| e.to_string())?.len();
    if !is_font(file) || size > 60_000_000 {
        return Err("this is not a font file".into());
    }
    let data = std::fs::read(file).map_err(|e| e.to_string())?;
    let mut db = Database::new();
    db.load_font_data(data.clone());
    let name = families(&db).into_iter().next().ok_or("this is not a font file")?;
    std::fs::create_dir_all(folder).map_err(|e| e.to_string())?;
    let target = place(folder, file, &name).ok_or("this is not a font file")?;
    if std::fs::read(&target).ok().as_ref() != Some(&data) {
        std::fs::write(target, data).map_err(|e| e.to_string())?;
    }
    Ok(name)
}

/// Where a font goes: over an earlier version of itself, but never over another font with the same file name.
fn place(folder: &Path, file: &Path, family: &str) -> Option<PathBuf> {
    let name = file.file_name()?.to_string_lossy().into_owned();
    let (stem, kind) = name.rsplit_once('.')?;
    let numbered = (2..1000).map(|n| folder.join(format!("{stem} {n}.{kind}")));
    std::iter::once(folder.join(&name))
        .chain(numbered)
        .find(|f| !f.exists() || families_in(f).iter().any(|n| n == family))
}

fn families_in(file: &Path) -> Vec<String> {
    let mut db = Database::new();
    let _ = db.load_font_file(file);
    families(&db)
}

/// Files of these families, among the fonts that the user added.
pub fn files_of(names: &[&str]) -> Vec<PathBuf> {
    files().into_iter().filter(|f| families_in(f).iter().any(|n| names.contains(&n.as_str()))).collect()
}

/// Families that the user added.
pub fn added() -> Vec<String> {
    let mut db = Database::new();
    for f in files() {
        let _ = db.load_font_file(f);
    }
    families(&db)
}

/// Families installed on this computer. Takes a moment.
pub fn installed() -> Vec<String> {
    let mut db = Database::new();
    db.load_system_fonts();
    // Names that start with '@' are for vertical writing.
    families(&db).into_iter().filter(|n| !n.starts_with('@') && !n.starts_with('.')).collect()
}

/// Loads added fonts into a renderer, also those that another window or program adds later.
#[derive(Default)]
pub(crate) struct Loaded {
    when: Option<SystemTime>,
    files: Vec<PathBuf>,
}

impl Loaded {
    pub fn update(&mut self, db: &mut Database) {
        let when = FOLDER.get().and_then(|f| std::fs::metadata(f).and_then(|m| m.modified()).ok());
        if when == self.when {
            return;
        }
        self.when = when;
        for f in files() {
            if !self.files.contains(&f) && db.load_font_file(&f).is_ok() {
                self.files.push(f);
            }
        }
    }
}
