//! Project model and editing commands, shared by the window and the MCP server.
mod command;
mod model;
pub mod pace;
mod store;
pub(crate) mod templates;

pub use command::{apply, parse_color, parse_srt, Caption, Command, Flags, LayerSpec, Place};
pub use model::*;
pub use pace::Pace;
pub use store::Store;
pub use templates::TEMPLATES;
