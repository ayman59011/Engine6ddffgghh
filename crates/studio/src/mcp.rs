//! The built-in MCP server: AI apps build and edit the open project with these tools.
use crate::{current, tools};
use base64::Engine;
use rmcp::model::{
    CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock, Implementation, ListToolsResult,
    PaginatedRequestParams, ServerCapabilities, ServerConfig, Tool,
};
use rmcp::service::RequestContext;
use rmcp::{ErrorData, RoleServer, ServerHandler, ServiceExt};
use serde_json::Value;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use studio_core::Store;

struct Server {
    /// A project given on the command line; otherwise the one open in the window.
    fixed: Option<PathBuf>,
}

impl Server {
    fn run(&self, name: &str, args: Value) -> tools::Answer {
        match (name, &self.fixed) {
            ("new_project", None) => tools::new_project(args),
            ("new_project", Some(_)) => Err("this server was started for one project".into()),
            (_, fixed) => {
                let store = fixed.as_ref().map_or_else(current::open, Store::open)?;
                tools::run(&store, name, args, &AtomicBool::new(false))
            }
        }
    }
}

fn content(part: tools::Part) -> ContentBlock {
    match part {
        tools::Part::Text(t) => ContentBlock::text(t),
        tools::Part::Image(png) => {
            ContentBlock::image(base64::engine::general_purpose::STANDARD.encode(png), "image/png")
        }
    }
}

impl ServerHandler for Server {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new("motion-studio", env!("CARGO_PKG_VERSION")))
            .with_instructions(tools::INSTRUCTIONS)
    }

    async fn list_tools(
        &self,
        _: Option<PaginatedRequestParams>,
        _: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, ErrorData> {
        let tool = |t: tools::Tool| {
            let schema = t.schema.as_object().cloned().unwrap_or_default();
            Tool::new(t.name, t.about, std::sync::Arc::new(schema))
        };
        Ok(ListToolsResult::with_all_items(tools::list(true).into_iter().map(tool).collect()))
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        _: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        // Problems go back to the model as tool errors, so it can correct itself.
        let result = match self.run(&request.name, Value::Object(request.arguments.unwrap_or_default())) {
            Ok(parts) => CallToolResult::success(parts.into_iter().map(content).collect()),
            Err(e) => CallToolResult::error(vec![ContentBlock::text(e)]),
        };
        Ok(result.into())
    }
}

pub fn serve(project: Option<PathBuf>) -> Result<(), String> {
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().map_err(|e| e.to_string())?;
    let result = runtime.block_on(async {
        let running = Server { fixed: project }.serve(rmcp::transport::stdio()).await.map_err(|e| e.to_string())?;
        running.waiting().await.map_err(|e| e.to_string())?;
        Ok(())
    });
    // A read of standard input cannot be cancelled, so do not wait for it.
    runtime.shutdown_background();
    result
}
