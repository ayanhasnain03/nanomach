use std::sync::Arc;

use rmcp::{
    handler::server::{router::tool::ToolRouter, wrapper::Parameters},
    model::{ServerCapabilities, ServerConfig},
    schemars, tool, tool_handler, tool_router, ErrorData as McpError, ServerHandler, ServiceExt,
};
use serde::Deserialize;
use serde_json::Value;

use crate::tools::ToolRegistry;

#[derive(Clone)]
pub struct NativeMcpServer {
    registry: Arc<ToolRegistry>,

    #[allow(dead_code)]
    tool_router: ToolRouter<Self>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct EchoArgs {

    pub text: String,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct InvokeArgs {

    pub name: String,

    #[serde(default)]
    pub arguments: Value,
}

#[tool_router]
impl NativeMcpServer {
    pub fn new(registry: Arc<ToolRegistry>) -> Self {
        Self {
            registry,
            tool_router: Self::tool_router(),
        }
    }

    #[tool(description = "Return local session metadata: OS, cwd, pid")]
    async fn agent_session_info(&self) -> Result<String, McpError> {
        self.invoke_native("session_info", Value::Object(Default::default()))
            .await
    }

    #[tool(description = "List native agent tool names available via agent_invoke")]
    async fn agent_list_tools(&self) -> Result<String, McpError> {
        Ok(self.registry.names().join(", "))
    }

    #[tool(description = "Echo text (smoke test)")]
    async fn agent_echo(
        &self,
        Parameters(args): Parameters<EchoArgs>,
    ) -> Result<String, McpError> {
        self.invoke_native("echo", serde_json::json!({ "text": args.text }))
            .await
    }

    #[tool(
        description = "Invoke any Safe native agent tool by name with a JSON arguments object. \
                       Ask/Dangerous tools may be denied."
    )]
    async fn agent_invoke(
        &self,
        Parameters(args): Parameters<InvokeArgs>,
    ) -> Result<String, McpError> {
        self.invoke_native(&args.name, args.arguments).await
    }

    async fn invoke_native(&self, name: &str, args: Value) -> Result<String, McpError> {

        match self.registry.permission_of(name) {
            Some(crate::tools::PermissionLevel::Safe) => {}
            Some(_) => {
                return Err(McpError::invalid_params(
                    format!("tool `{name}` is not Safe — use the TUI for Ask tools"),
                    None,
                ));
            }
            None => {
                return Err(McpError::invalid_params(
                    format!("unknown tool `{name}`"),
                    None,
                ));
            }
        }

        self.registry.execute(name, args).await.map_err(|e| {
            McpError::internal_error(e.to_string(), None)
        })
    }
}

#[tool_handler]
impl ServerHandler for NativeMcpServer {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_instructions(
                "AI Computer Agent native tools over MCP. Prefer agent_list_tools then agent_invoke.",
            )
    }
}

pub async fn serve_stdio(registry: Arc<ToolRegistry>) -> anyhow::Result<()> {
    let server = NativeMcpServer::new(registry);
    let service = server.serve(rmcp::transport::stdio()).await?;
    service.waiting().await?;
    Ok(())
}

#[allow(dead_code)]
pub fn status(registry: &ToolRegistry) -> String {
    let safe = registry
        .names()
        .into_iter()
        .filter(|n| {
            matches!(
                registry.permission_of(n),
                Some(crate::tools::PermissionLevel::Safe)
            )
        })
        .collect::<Vec<_>>();
    format!(
        "mcp server — rmcp  ·  `ai-computer-agent --mcp`  ·  {} Safe tools via agent_invoke  ·  TUI uses /mcp for client hub",
        safe.len()
    )
}
