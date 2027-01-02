//! `motion-studio [project.json]` opens the window.
//! `motion-studio mcp [project.json]` serves AI apps over MCP on stdin and stdout.
//! `motion-studio render project.json out.mp4` exports without a window.
//! `motion-studio pack project.json out.motion` puts the project and all its files in one file.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod app;
mod bring;
mod cells;
mod chat;
mod collage;
mod connect;
mod current;
mod edited;
mod facts;
mod fetch;
mod files;
mod follow;
mod graphics;
mod layers;
mod mcp;
mod news;
mod own;
mod pack;
mod report;
mod rhythm;
mod shelf;
mod speech;
mod tools;
mod voice;

use std::path::PathBuf;
use studio_core::Store;

fn main() {
    studio_render::fonts::keep_in(current::home().join("fonts"));
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.first().map(String::as_str) {
        Some("mcp") => mcp::serve(args.get(1).map(PathBuf::from)),
        Some("render") => render(&args[1..]),
        Some("pack") => pack(&args[1..]),
        Some("measure") => graphics::answer(),
        first => {
            report::start();
            let result = app::run(first.map(PathBuf::from));
            if let Err(e) = &result {
                report::fatal(e);
            }
            result
        }
    };
    if let Err(e) = result {
        eprintln!("error: {e}");
        std::process::exit(1);
    }
}

fn render(args: &[String]) -> Result<(), String> {
    let [project, out] = args else { return Err("usage: render <project.json> <out.mp4|gif|png>".into()) };
    let store = existing(project)?;
    studio_render::export(&store.load()?, store.dir(), out.as_ref(), Default::default(), &mut |_| true)
}

fn pack(args: &[String]) -> Result<(), String> {
    let [project, out] = args else { return Err("usage: pack <project.json> <out.motion>".into()) };
    let store = existing(project)?;
    pack::pack(&store.load()?, store.dir(), out.as_ref(), &mut |_| true)
}

fn existing(project: &str) -> Result<Store, String> {
    if !std::path::Path::new(project).is_file() {
        return Err(format!("no project at {project}"));
    }
    Store::open(project)
}
