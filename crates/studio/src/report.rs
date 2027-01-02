//! Makes start-up failures visible. The window build has no console, so without this
//! the program would just vanish.
use crate::current;
use std::io::Write;
use std::path::PathBuf;

pub fn log_path() -> PathBuf {
    current::home().join("error.log")
}

pub fn log(line: &str) {
    eprintln!("{line}");
    let _ = std::fs::create_dir_all(current::home());
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(log_path()) {
        let _ = writeln!(f, "{line}");
    }
}

/// Starts a new log and records any crash in it.
pub fn start() {
    let _ = std::fs::remove_file(log_path());
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        log(&format!("crash: {info}"));
        default(info);
    }));
}

pub fn fatal(message: &str) {
    log(message);
    rfd::MessageDialog::new()
        .set_level(rfd::MessageLevel::Error)
        .set_title("Motion Studio")
        .set_description(format!("تعذّر تشغيل التطبيق. أرسل صورة هذه الرسالة.\n\n{message}\n\n{}", log_path().display()))
        .show();
}
