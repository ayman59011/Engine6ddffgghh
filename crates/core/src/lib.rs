//! Project model and editing commands, shared by the window and the MCP server.
mod brand;
mod command;
pub mod curve;
mod designs;
mod figures;
pub mod links;
mod model;
pub mod morph;
pub mod outline;
pub mod pace;
pub mod pages;
pub mod space;
mod store;
pub(crate) mod templates;

pub use brand::{contrast, Brand, MOST_COLORS};
pub use command::{apply, parse_color, parse_srt, Caption, Command, Flags, LayerSpec, Place};
pub use curve::Curve;
pub use figures::{Chart, ChartKind, Qr, Series, Table};
pub use links::{Frame, Link};
pub use model::*;
pub use morph::{Form, Morph};
pub use outline::{Outline, OutlineKey};
pub use pace::Pace;
pub use pages::Page;
pub use space::{Camera, CameraProp, Plane, Pose};
pub use store::Store;
pub use templates::TEMPLATES;
