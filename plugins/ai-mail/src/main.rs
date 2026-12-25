mod panel;
mod store;

use anyhow::{Context, Result, bail};
use rmcp::{
    ErrorData, RoleServer, ServerHandler, ServiceExt,
    model::{
        CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock, Implementation,
        ListToolsResult, PaginatedRequestParams, ServerCapabilities, ServerConfig, Tool,
    },
    service::RequestContext,
};
use serde_json::{Value, json};
use std::path::PathBuf;

struct Mail(PathBuf);

impl ServerHandler for Mail {
    fn get_info(&self) -> ServerConfig {
        let mut info = ServerConfig::new(ServerCapabilities::builder().enable_tools().build());
        info.server_info = Implementation::new("ai-mail", env!("CARGO_PKG_VERSION"));
        info
    }
    async fn list_tools(
        &self,
        _: Option<PaginatedRequestParams>,
        _: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, ErrorData> {
        let schema = json!({"type":"object","additionalProperties":false,
        "required":["subject","body","source","kind"],
        "properties":{
          "subject":{"type":"string","minLength":1,"maxLength":120},
          "source":{"type":"string","description":"Chat or schedule label","minLength":1,"maxLength":80},
          "kind":{"type":"string","enum":["result","decision","blocked"]},
          "body":{"type":"string","description":"Plain text outcome, evidence and next step","minLength":1,"maxLength":3800}
        }});
        Ok(ListToolsResult::with_all_items(vec![Tool::new(
            "send_mail",
            "Deliver one letter to the user's local AI Mail inbox only when requested by the user or schedule. No secrets or external recipients.",
            schema.as_object().unwrap().clone(),
        )]))
    }
    async fn call_tool(
        &self,
        req: CallToolRequestParams,
        ctx: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        if req.name != "send_mail" {
            return Err(ErrorData::invalid_params("Unknown tool", None));
        }
        let args = Value::Object(req.arguments.unwrap_or_default());
        let project = ctx
            .meta
            .get("dev.duskcode/project")
            .and_then(Value::as_str)
            .and_then(|s| std::path::Path::new(s).file_name())
            .and_then(|s| s.to_str())
            .unwrap_or_default()
            .chars()
            .filter(|c| !c.is_control())
            .take(100)
            .collect::<String>();
        let path = self.0.clone();
        let delivery =
            tokio::task::spawn_blocking(move || store::deliver(&path, args, &project)).await;
        let result = match delivery {
            Ok(Ok(())) => {
                CallToolResult::success(vec![ContentBlock::text("Delivered to AI Mail.")])
            }
            Ok(Err(store::Failure::Invalid)) => CallToolResult::error(vec![ContentBlock::text(
                "Check required fields, length and single-line subject and source.",
            )]),
            _ => CallToolResult::error(vec![ContentBlock::text(
                "Could not save this letter. Check the local inbox and available disk space.",
            )]),
        };
        Ok(result.into())
    }
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<()> {
    let dir = std::env::var_os("DUSKCODE_PLUGIN_DATA")
        .filter(|p| !p.is_empty())
        .context("Missing plugin data directory")?;
    let path = PathBuf::from(dir).join("mail.sqlite3");
    match std::env::args().nth(1).as_deref() {
        Some("mcp") => {
            Mail(path)
                .serve(rmcp::transport::stdio())
                .await?
                .waiting()
                .await?;
        }
        Some("panel") => panel::run(store::open(&path)?).await?,
        _ => bail!("Expected mcp or panel"),
    }
    Ok(())
}
