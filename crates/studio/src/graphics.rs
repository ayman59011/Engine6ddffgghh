//! Decides what the graphics card does. It is measured once in a program of its own, so that a driver that
//! crashes takes nothing with it.
use crate::current::{self, Settings};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use studio_render::{gpu, media, speed::Speed};

/// The choices, as they are in the settings. Empty means what was measured to be faster.
pub const CARD: &str = "card";
pub const PROCESSOR: &str = "processor";

fn file() -> PathBuf {
    current::home().join("speed.json")
}

/// What was measured on this computer.
pub fn known() -> Option<Speed> {
    serde_json::from_slice(&std::fs::read(file()).ok()?).ok()
}

/// Does as the settings say.
pub fn follow(settings: &Settings) {
    match settings.graphics.as_str() {
        CARD => {
            gpu::want(true);
            media::read_on_card(true);
        }
        PROCESSOR => {
            gpu::want(false);
            media::read_on_card(false);
        }
        _ => known().unwrap_or_default().follow(),
    }
}

/// Measures in another run of this program, and remembers it.
pub fn measure() -> Result<Speed, String> {
    let mut command = Command::new(std::env::current_exe().map_err(|e| e.to_string())?);
    command.arg("measure").stdin(Stdio::null()).stderr(Stdio::null());
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut command, 0x0800_0000); // no console window
    let out = command.output().map_err(|e| e.to_string())?;
    // Without an answer the card is not used.
    let speed: Speed = serde_json::from_slice(&out.stdout).unwrap_or_default();
    let _ = std::fs::create_dir_all(current::home());
    let _ = std::fs::write(file(), serde_json::to_vec(&speed).unwrap_or_default());
    if out.status.success() {
        Ok(speed)
    } else {
        Err("the graphics card could not be measured".into())
    }
}

/// The other run: writes what it measured.
pub fn answer() -> Result<(), String> {
    let folder = std::env::temp_dir().join(format!("motion-studio-speed-{}", std::process::id()));
    let speed = Speed::measure(&folder);
    let _ = std::fs::remove_dir_all(&folder);
    println!("{}", serde_json::to_string(&speed?).map_err(|e| e.to_string())?);
    Ok(())
}
