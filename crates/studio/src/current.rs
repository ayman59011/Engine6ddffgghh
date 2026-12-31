//! Remembers which project is open, so the MCP server edits what the window shows.
use std::path::PathBuf;
use studio_core::Store;

/// `MOTION_STUDIO_HOME`, or `MotionStudio` in the user's home folder.
pub fn home() -> PathBuf {
    if let Some(dir) = std::env::var_os("MOTION_STUDIO_HOME") {
        return dir.into();
    }
    let user = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")).unwrap_or_default();
    PathBuf::from(user).join("MotionStudio")
}

pub fn set(store: &Store) -> Result<(), String> {
    std::fs::create_dir_all(home()).map_err(|e| e.to_string())?;
    std::fs::write(home().join("current"), store.path.to_string_lossy().as_bytes()).map_err(|e| e.to_string())
}

/// The open project, or a new one in the home folder.
pub fn open() -> Result<Store, String> {
    if let Ok(path) = std::fs::read_to_string(home().join("current")) {
        if PathBuf::from(&path).is_file() {
            return Store::open(path);
        }
    }
    std::fs::create_dir_all(home()).map_err(|e| e.to_string())?;
    let store = Store::open(home().join("untitled.json"))?;
    set(&store)?;
    Ok(store)
}
