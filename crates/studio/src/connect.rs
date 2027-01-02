//! Connects Claude Desktop to this app by adding it to Claude's settings file.
use serde_json::{json, Value};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

const NAME: &str = "motion-studio";
const FILE: &str = "claude_desktop_config.json";

/// Folders where Claude Desktop keeps its settings: the usual one, and the private copy of the Store version.
fn folders() -> Vec<PathBuf> {
    let env = |k: &str| std::env::var_os(k).map(PathBuf::from);
    if let Some(d) = env("MOTION_STUDIO_CLAUDE") {
        return Some(d).into_iter().filter(|d| d.is_dir()).collect();
    }
    let usual = if cfg!(windows) { env("APPDATA") } else { env("HOME").map(|h| h.join(".config")) };
    let mut all: Vec<PathBuf> = usual.map(|d| d.join("Claude")).into_iter().collect();
    if let Some(packages) = env("LOCALAPPDATA").and_then(|d| std::fs::read_dir(d.join("Packages")).ok()) {
        let claude = packages.flatten().filter(|e| e.file_name().to_string_lossy().starts_with("Claude_"));
        all.extend(claude.map(|e| e.path().join("LocalCache").join("Roaming").join("Claude")));
    }
    all.retain(|d| d.is_dir());
    all
}

fn entry() -> Result<Value, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    Ok(json!({ "command": exe.to_string_lossy(), "args": ["mcp"] }))
}

fn load(file: &Path) -> Result<(Option<Vec<u8>>, Value), String> {
    let old = match std::fs::read(file) {
        Ok(b) => Some(b),
        Err(e) if e.kind() == ErrorKind::NotFound => None,
        Err(e) => return Err(e.to_string()),
    };
    let text = old.as_deref().map(|b| b.strip_prefix(b"\xef\xbb\xbf").unwrap_or(b)).unwrap_or_default();
    let value = if text.iter().all(u8::is_ascii_whitespace) {
        json!({})
    } else {
        serde_json::from_slice(text).map_err(|_| "claude settings are damaged".to_string())?
    };
    Ok((old, value))
}

/// Adds this app, or with `None` removes it. Everything else in the file stays, and the old file is kept beside it.
fn write(file: &Path, entry: Option<&Value>) -> Result<(), String> {
    let (old, mut all) = load(file)?;
    let damaged = || "claude settings are damaged".to_string();
    let servers = all.as_object_mut().ok_or_else(damaged)?.entry("mcpServers").or_insert_with(|| json!({}));
    let servers = servers.as_object_mut().ok_or_else(damaged)?;
    if servers.get(NAME) == entry {
        return Ok(());
    }
    match entry {
        Some(e) => servers.insert(NAME.into(), e.clone()),
        None => servers.remove(NAME),
    };
    let text = |e: std::io::Error| e.to_string();
    if let Some(old) = old {
        std::fs::write(file.with_extension("json.before-motion-studio"), old).map_err(text)?;
    }
    let new = file.with_extension("json.motion-studio-tmp");
    std::fs::write(&new, serde_json::to_vec_pretty(&all).map_err(|e| e.to_string())?).map_err(text)?;
    std::fs::rename(&new, file).map_err(text)
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Link {
    /// Claude Desktop is not on this computer.
    Missing,
    Off,
    On,
}

fn linked(folder: &Path) -> bool {
    load(&folder.join(FILE)).is_ok_and(|(_, v)| v["mcpServers"].get(NAME).is_some())
}

pub fn state() -> Link {
    let all = folders();
    if all.is_empty() {
        Link::Missing
    } else if all.iter().any(|d| linked(d)) {
        Link::On
    } else {
        Link::Off
    }
}

pub fn link(on: bool) -> Result<(), String> {
    let entry = entry()?;
    let all = folders();
    if all.is_empty() {
        return Err("claude desktop is missing".into());
    }
    all.iter().try_for_each(|d| write(&d.join(FILE), on.then_some(&entry)))
}

/// Keeps an existing link working after the app was moved or replaced by a newer copy.
pub fn refresh() {
    let Ok(entry) = entry() else { return };
    for d in folders().iter().filter(|d| linked(d)) {
        if let Err(e) = write(&d.join(FILE), Some(&entry)) {
            crate::report::log(&format!("claude link: {e}"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn linking_keeps_other_settings_and_a_copy() {
        let dir = std::env::temp_dir().join(format!("studio-link-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join(FILE);
        let old = "\u{feff}{\"theme\":\"dark\",\"mcpServers\":{\"other\":{\"command\":\"x\"}}}";
        std::fs::write(&file, old).unwrap();
        assert!(!linked(&dir));
        let entry = entry().unwrap();
        write(&file, Some(&entry)).unwrap();
        let (_, v) = load(&file).unwrap();
        assert_eq!((&v["theme"], &v["mcpServers"]["other"]["command"]), (&json!("dark"), &json!("x")));
        assert_eq!(v["mcpServers"][NAME], entry);
        assert_eq!(std::fs::read_to_string(file.with_extension("json.before-motion-studio")).unwrap(), old);
        assert!(linked(&dir));
        write(&file, None).unwrap();
        let (_, v) = load(&file).unwrap();
        assert!(!linked(&dir) && v["mcpServers"]["other"]["command"] == "x");

        // A damaged file is left alone.
        std::fs::write(&file, "{ broken").unwrap();
        assert!(write(&file, Some(&entry)).is_err());
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "{ broken");
        // A missing one is created.
        std::fs::remove_file(&file).unwrap();
        write(&file, Some(&entry)).unwrap();
        assert!(linked(&dir));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
