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
    let mut list = recent();
    list.retain(|p| *p != store.path);
    list.insert(0, store.path.clone());
    list.truncate(24);
    let lines: Vec<_> = list.iter().map(|p| p.to_string_lossy()).collect();
    // Only a convenience, so a failure here does not stop the project from opening.
    let _ = std::fs::write(home().join("recent"), lines.join("\n"));
    std::fs::write(home().join("current"), store.path.to_string_lossy().as_bytes()).map_err(|e| e.to_string())
}

/// Projects opened before, newest first.
pub fn recent() -> Vec<PathBuf> {
    let list = std::fs::read_to_string(home().join("recent")).unwrap_or_default();
    list.lines().map(PathBuf::from).filter(|p| p.is_file()).collect()
}

/// A project file in the home folder whose name is not taken yet.
pub fn unused(name: &str) -> PathBuf {
    free(name, |n| home().join(format!("{n}.json")))
}

/// `name`, or with a number after it, for which `path` gives one that is not there yet.
pub fn free(name: &str, path: impl Fn(&str) -> PathBuf) -> PathBuf {
    let numbered = (2..10_000).map(|n| path(&format!("{name} {n}")));
    std::iter::once(path(name)).chain(numbered).find(|p| !p.exists()).unwrap_or_else(|| path(name))
}

/// Choices that belong to the user, not to a project.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Settings {
    pub english: bool,
    /// The user has read what the assistant sends.
    pub assistant_agreed: bool,
    /// The Claude model of the assistant; empty for the usual one.
    pub model: String,
    /// How speech is turned into subtitles; empty for the usual way.
    pub speech_model: String,
    pub speech_language: String,
    /// The voice that reads texts aloud; empty for the first.
    pub voice: String,
    /// Do not ask whether there is a newer version.
    pub no_news: bool,
    /// The newer version whose notice was closed.
    pub old_news: String,
    /// What draws: `graphics::CARD` or `graphics::PROCESSOR`; empty for the faster one.
    pub graphics: String,
    /// The colours and fonts of the user's brand.
    pub brand: studio_core::Brand,
    /// File of the brand's logo in the home folder; empty without one.
    pub logo: String,
}

impl Settings {
    pub fn load() -> Self {
        std::fs::read(home().join("settings.json"))
            .ok()
            .and_then(|d| serde_json::from_slice(&d).ok())
            .unwrap_or_default()
    }
    pub fn save(&self) {
        let _ = std::fs::create_dir_all(home());
        let _ = std::fs::write(home().join("settings.json"), serde_json::to_vec_pretty(self).unwrap_or_default());
    }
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
