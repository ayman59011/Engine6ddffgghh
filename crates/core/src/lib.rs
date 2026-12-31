//! Project model and editing commands, shared by the window and the MCP server.
mod command;
mod model;
mod store;
pub(crate) mod templates;

pub use command::{apply, parse_color, Command, LayerSpec};
pub use model::*;
pub use store::Store;
pub use templates::TEMPLATES;
