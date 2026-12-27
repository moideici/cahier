//! `cahier-mcp [--dossier chemin]…` : le serveur MCP de Cahier, sur stdio.
//!
//! Dossiers autorisés : ceux de `--dossier`, sinon ceux de `mcp.json` (`{"folders":[…]}` dans
//! `%LOCALAPPDATA%\Cahier`), sinon Documents.

mod backend;
mod tools;

use std::path::PathBuf;
use std::sync::Mutex;

use rmcp::model::{
    CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock, Implementation,
    ListToolsResult, PaginatedRequestParams, ServerCapabilities, ServerConfig, Tool,
    ToolAnnotations,
};
use rmcp::service::RequestContext;
use rmcp::{ErrorData, RoleServer, ServerHandler, ServiceExt};
use serde_json::Value;

struct Server {
    backend: Mutex<backend::Backend>,
}

impl ServerHandler for Server {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new("cahier", env!("CARGO_PKG_VERSION")))
            .with_instructions(tools::INSTRUCTIONS)
    }

    async fn list_tools(
        &self,
        _: Option<PaginatedRequestParams>,
        _: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, ErrorData> {
        let list = tools::definitions()
            .into_iter()
            .map(|(name, description, read_only, schema)| {
                let schema = schema.as_object().cloned().unwrap_or_default();
                let annotations = ToolAnnotations::new()
                    .read_only(read_only)
                    .destructive(false)
                    .open_world(false);
                Tool::new(name, description, schema).with_annotations(annotations)
            })
            .collect();
        Ok(ListToolsResult::with_all_items(list))
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        _: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        let args = Value::Object(request.arguments.unwrap_or_default());
        let mut backend = self.backend.lock().unwrap_or_else(|e| e.into_inner());
        // Une panique du moteur ne coupe pas le serveur.
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            tools::call(&mut backend, &request.name, &args)
        }))
        .unwrap_or_else(|_| {
            Err(cahier_mcp::Error::new(
                "invalid_op",
                "erreur interne : rien n’a été confirmé",
            ))
        });
        let result = match outcome {
            Ok(out) => {
                let mut content = vec![ContentBlock::text(out.value.to_string())];
                if let Some(png) = out.image {
                    content.push(ContentBlock::image(png, "image/png"));
                }
                CallToolResult::success(content)
            }
            Err(e) => CallToolResult::error(vec![ContentBlock::text(e.0.to_string())]),
        };
        Ok(result.into())
    }
}

fn folders() -> Vec<PathBuf> {
    let mut args = std::env::args_os().skip(1);
    let mut out = Vec::new();
    while let Some(a) = args.next() {
        if a == "--dossier"
            && let Some(dir) = args.next()
        {
            out.push(PathBuf::from(dir));
        }
    }
    if !out.is_empty() {
        return out;
    }
    let set: Vec<PathBuf> = std::fs::read(cahier_mcp::live::data_dir().join("mcp.json"))
        .ok()
        .and_then(|d| serde_json::from_slice::<Value>(&d).ok())
        .and_then(|v| serde_json::from_value(v["folders"].clone()).ok())
        .unwrap_or_default();
    if !set.is_empty() {
        return set;
    }
    dirs::document_dir().into_iter().collect()
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let server = Server {
        backend: Mutex::new(backend::Backend::new(folders())),
    };
    let service = server.serve(rmcp::transport::stdio()).await?;
    service.waiting().await?;
    Ok(())
}
