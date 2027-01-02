use crate::*;
use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};

const UNDO_STEPS: usize = 100;

/// A project file on disk. The window and the MCP server are separate processes,
/// so every edit takes a file lock, reads the latest file and writes it back.
#[derive(Clone, Debug)]
pub struct Store {
    pub path: PathBuf,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct History {
    undo: Vec<Project>,
    redo: Vec<Project>,
}

fn text<E: std::fmt::Display>(e: E) -> String {
    e.to_string()
}

fn write_atomic(path: &Path, data: &[u8]) -> Result<(), String> {
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, data).and_then(|_| fs::rename(&tmp, path)).map_err(text)
}

impl Store {
    /// Opens the project, creating an empty one if the file is missing.
    pub fn open(path: impl Into<PathBuf>) -> Result<Self, String> {
        let store = Self { path: std::path::absolute(path.into()).map_err(text)? };
        let _lock = store.lock()?;
        if !store.path.exists() {
            store.write(&Project::default())?;
        } else {
            store.load()?;
        }
        Ok(store)
    }

    /// Folder that media paths are relative to and exports go into.
    pub fn dir(&self) -> &Path {
        self.path.parent().unwrap_or(Path::new("."))
    }

    fn lock(&self) -> Result<File, String> {
        let file = File::create(self.path.with_extension("lock")).map_err(text)?;
        file.lock().map_err(text)?;
        Ok(file)
    }

    pub fn load(&self) -> Result<Project, String> {
        let data = fs::read(&self.path).map_err(text)?;
        serde_json::from_slice(&data).map_err(|e| format!("cannot read {}: {e}", self.path.display()))
    }

    fn write(&self, p: &Project) -> Result<(), String> {
        write_atomic(&self.path, &serde_json::to_vec_pretty(p).map_err(text)?)
    }

    fn history(&self) -> Result<History, String> {
        match fs::read(self.path.with_extension("history")) {
            Ok(data) => Ok(serde_json::from_slice(&data).unwrap_or_default()),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(History::default()),
            Err(e) => Err(text(e)),
        }
    }

    fn write_history(&self, h: &History) -> Result<(), String> {
        write_atomic(&self.path.with_extension("history"), &serde_json::to_vec(h).map_err(text)?)
    }

    /// Applies all commands as one undo step, or none of them.
    pub fn edit(&self, commands: Vec<Command>) -> Result<(Project, Vec<u64>), String> {
        let _lock = self.lock()?;
        let before = self.load()?;
        let mut project = before.clone();
        let mut created = Vec::new();
        // Going to another page is not a change that could be undone.
        let only_looks = commands.iter().all(|c| matches!(c, Command::OpenPage { .. }));
        for (i, c) in commands.into_iter().enumerate() {
            created.extend(apply(&mut project, c).map_err(|e| format!("command {i}: {e}"))?);
        }
        if project != before && only_looks {
            self.write(&project)?;
        } else if project != before {
            let mut h = self.history()?;
            h.undo.push(before);
            if h.undo.len() > UNDO_STEPS {
                h.undo.remove(0);
            }
            h.redo.clear();
            self.write_history(&h)?;
            self.write(&project)?;
        }
        Ok((project, created))
    }

    /// Puts an earlier version back as one undo step.
    pub fn restore(&self, earlier: &Project) -> Result<(), String> {
        let _lock = self.lock()?;
        let before = self.load()?;
        if *earlier == before {
            return Ok(());
        }
        let mut h = self.history()?;
        h.undo.push(before);
        h.redo.clear();
        self.write_history(&h)?;
        self.write(earlier)
    }

    pub fn undo(&self) -> Result<Project, String> {
        self.travel(false)
    }

    pub fn redo(&self) -> Result<Project, String> {
        self.travel(true)
    }

    fn travel(&self, forward: bool) -> Result<Project, String> {
        let _lock = self.lock()?;
        let current = self.load()?;
        let mut h = self.history()?;
        let (from, to) = if forward { (&mut h.redo, &mut h.undo) } else { (&mut h.undo, &mut h.redo) };
        let Some(next) = from.pop() else { return Ok(current) };
        // The way back leads to the page that was changed too.
        let mut current = current;
        current.open_page(next.page);
        to.push(current);
        self.write_history(&h)?;
        self.write(&next)?;
        Ok(next)
    }
}
