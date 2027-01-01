//! The built-in MCP server: AI apps build and edit the open project with these tools.
use crate::current;
use base64::Engine;
use rmcp::handler::server::router::tool::ToolRouter;
use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::{CallToolResult, ContentBlock, ServerCapabilities, ServerConfig};
use rmcp::{tool, tool_handler, tool_router, ServerHandler, ServiceExt};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::json;
use std::path::PathBuf;
use studio_core::{Command, Store, FONTS, TEMPLATES};
use studio_render::Renderer;

const INSTRUCTIONS: &str = "Motion Studio edits videos and pictures made of layers on a timeline. \
Call get_project first. Change it with edit, which applies a list of commands as one undo step; \
the user sees the change in the window at once. x and y are the centre of a layer in canvas pixels, \
times are in seconds, colours are #rrggbb or #rrggbbaa. Animate with keyframe commands. \
Cut a clip with split, then remove_layer the part you do not want. set_clip sets speed, crop and fades. \
set_transitions, set_style (outline, shadow), set_mask and set_effects shape how a layer looks. \
Check your work with preview at a few times before export. Arabic text is supported.";

#[derive(Deserialize, JsonSchema)]
struct EditArgs {
    /// Applied in order, all or none. New layers get ids in the order they are added,
    /// starting at the project's next_id.
    commands: Vec<Command>,
}

#[derive(Deserialize, JsonSchema)]
struct PreviewArgs {
    /// Seconds.
    t: f32,
}

#[derive(Deserialize, JsonSchema)]
struct ExportArgs {
    /// File name such as `clip.mp4`, `clip.gif` or `cover.png`. Saved in the project's exports folder.
    filename: String,
    /// For .png: the moment to save.
    #[serde(default)]
    t: f32,
}

#[derive(Deserialize, JsonSchema)]
struct NewArgs {
    /// Letters, digits, spaces, '-' and '_'.
    name: String,
}

#[derive(Clone)]
struct Server {
    /// A project given on the command line; otherwise the one open in the window.
    fixed: Option<PathBuf>,
    tool_router: ToolRouter<Self>,
}

type Reply = Result<CallToolResult, rmcp::ErrorData>;

/// Problems go back to the model as tool errors, so it can correct itself.
fn reply(result: Result<Vec<ContentBlock>, String>) -> Reply {
    Ok(match result {
        Ok(content) => CallToolResult::success(content),
        Err(e) => CallToolResult::error(vec![ContentBlock::text(e)]),
    })
}

fn text(value: serde_json::Value) -> Result<Vec<ContentBlock>, String> {
    Ok(vec![ContentBlock::text(value.to_string())])
}

#[tool_router(router = tool_router)]
impl Server {
    fn store(&self) -> Result<Store, String> {
        match &self.fixed {
            Some(path) => Store::open(path),
            None => current::open(),
        }
    }

    fn describe(&self) -> Result<Vec<ContentBlock>, String> {
        let store = self.store()?;
        let templates: Vec<_> = TEMPLATES.iter().map(|(n, d)| json!({ "name": n, "use": d })).collect();
        text(json!({ "file": store.path, "project": store.load()?, "templates": templates, "fonts": FONTS }))
    }

    #[tool(description = "The open project: canvas, layers, keyframes, effects, and the ready templates.")]
    async fn get_project(&self) -> Reply {
        reply(self.describe())
    }

    #[tool(description = "Change the open project: canvas, layers, keyframes, effects, templates.")]
    async fn edit(&self, Parameters(args): Parameters<EditArgs>) -> Reply {
        reply(self.store().and_then(|s| {
            let (p, created) = s.edit(args.commands)?;
            text(json!({ "created_ids": created, "layers": p.layers.len() }))
        }))
    }

    #[tool(description = "Undo the last edit, whether made by you or the user.")]
    async fn undo(&self) -> Reply {
        reply(self.store().and_then(|s| s.undo()).and_then(|p| text(json!({ "layers": p.layers.len() }))))
    }

    #[tool(description = "Redo the last undone edit.")]
    async fn redo(&self) -> Reply {
        reply(self.store().and_then(|s| s.redo()).and_then(|p| text(json!({ "layers": p.layers.len() }))))
    }

    #[tool(description = "See the frame at a moment as a picture.")]
    async fn preview(&self, Parameters(args): Parameters<PreviewArgs>) -> Reply {
        reply(self.store().and_then(|s| {
            let p = s.load()?;
            let zoom = 960.0 / p.width.max(p.height) as f32;
            let png = Renderer::new(s.dir()).frame(&p, args.t, zoom)?.encode_png().map_err(|e| e.to_string())?;
            let data = base64::engine::general_purpose::STANDARD.encode(png);
            Ok(vec![ContentBlock::image(data, "image/png")])
        }))
    }

    #[tool(description = "Export the project to MP4 (with sound), GIF or PNG.")]
    async fn export(&self, Parameters(args): Parameters<ExportArgs>) -> Reply {
        reply(self.store().and_then(|s| {
            let name = std::path::Path::new(&args.filename);
            if name.file_name() != Some(name.as_os_str()) {
                return Err("give a file name without folders".into());
            }
            let dir = s.dir().join("exports");
            std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
            let out = dir.join(name);
            let options = studio_render::Options { at: args.t, ..Default::default() };
            studio_render::export(&s.load()?, s.dir(), &out, options, &mut |_| true)?;
            text(json!({ "saved": out }))
        }))
    }

    #[tool(description = "Create an empty project and open it in the window. An existing one of that name is opened.")]
    async fn new_project(&self, Parameters(args): Parameters<NewArgs>) -> Reply {
        let ok = !args.name.trim().is_empty() && args.name.chars().all(|c| c.is_alphanumeric() || " -_".contains(c));
        reply(if !ok {
            Err("use letters, digits, spaces, '-' and '_' in the name".into())
        } else if self.fixed.is_some() {
            Err("this server was started for one project".into())
        } else {
            std::fs::create_dir_all(current::home())
                .map_err(|e| e.to_string())
                .and_then(|_| Store::open(current::home().join(format!("{}.json", args.name.trim()))))
                .and_then(|s| current::set(&s))
                .and_then(|_| self.describe())
        })
    }
}

#[tool_handler(router = self.tool_router)]
impl ServerHandler for Server {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build()).with_instructions(INSTRUCTIONS)
    }
}

pub fn serve(project: Option<PathBuf>) -> Result<(), String> {
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().map_err(|e| e.to_string())?;
    runtime.block_on(async {
        let server = Server { fixed: project, tool_router: Server::tool_router() };
        let running = server.serve(rmcp::transport::stdio()).await.map_err(|e| e.to_string())?;
        running.waiting().await.map_err(|e| e.to_string())?;
        Ok(())
    })
}
