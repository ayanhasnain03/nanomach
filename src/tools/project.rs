//! Project understanding tools — Cursor-style repo overview for the agent.

use std::sync::Arc;

use futures::FutureExt;
use serde_json::Value;

use super::registry::ToolRegistry;
use super::traits::{PermissionLevel, ToolError, ToolInvoke, ToolSpec};
use crate::workspace;

pub fn register(registry: &ToolRegistry) {
    registry.register(Arc::new(ProjectOverview));
}

struct ProjectOverview;

impl ToolInvoke for ProjectOverview {
    fn spec(&self) -> &ToolSpec {
        use std::sync::OnceLock;
        static SPEC: OnceLock<ToolSpec> = OnceLock::new();
        SPEC.get_or_init(|| ToolSpec {
            name: "project_overview".into(),
            description: "Deep workspace briefing: identity, README, key entry files with previews, \
source layout, and git branch. Call this BEFORE explaining the project — never answer with list_dir alone."
                .into(),
            parameters: serde_json::json!({
                "type": "object",
                "properties": {},
                "additionalProperties": false
            }),
            permission: PermissionLevel::Safe,
        })
    }

    fn execute(&self, _args: Value) -> futures::future::BoxFuture<'_, Result<String, ToolError>> {
        async move {
            tokio::task::spawn_blocking(workspace::project_overview_report)
                .await
                .map_err(|e| ToolError::msg(format!("project_overview join: {e}")))
        }
        .boxed()
    }
}
