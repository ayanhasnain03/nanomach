use std::collections::HashMap;
use std::sync::{Arc, RwLock};

use rig_core::completion::ToolDefinition;
use rig_core::message::ToolName;
use serde_json::Value;

use super::traits::{PermissionLevel, ToolError, ToolInvoke};

#[cfg(test)]
use super::traits::ToolSpec;

#[derive(Clone, Default)]
pub struct ToolRegistry {
    tools: Arc<RwLock<HashMap<String, Arc<dyn ToolInvoke>>>>,
}

impl ToolRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register(&self, tool: Arc<dyn ToolInvoke>) {
        let name = tool.spec().name.clone();
        self.tools
            .write()
            .expect("tool registry poisoned")
            .insert(name, tool);
    }

    pub fn unregister(&self, name: &str) -> bool {
        self.tools
            .write()
            .expect("tool registry poisoned")
            .remove(name)
            .is_some()
    }

    pub fn get(&self, name: &str) -> Option<Arc<dyn ToolInvoke>> {
        self.tools
            .read()
            .expect("tool registry poisoned")
            .get(name)
            .cloned()
    }

    pub fn names(&self) -> Vec<String> {
        let mut names: Vec<_> = self
            .tools
            .read()
            .expect("tool registry poisoned")
            .keys()
            .cloned()
            .collect();
        names.sort();
        names
    }

    #[allow(dead_code)]
    pub fn is_empty(&self) -> bool {
        self.tools
            .read()
            .expect("tool registry poisoned")
            .is_empty()
    }

    #[allow(dead_code)]
    pub fn len(&self) -> usize {
        self.tools.read().expect("tool registry poisoned").len()
    }

    pub fn rig_definitions(&self) -> Vec<ToolDefinition> {
        let guard = self.tools.read().expect("tool registry poisoned");
        guard
            .values()
            .filter_map(|tool| {
                let spec = tool.spec();
                let name = ToolName::new(&spec.name).ok()?;
                Some(ToolDefinition::new(
                    name,
                    spec.description.clone(),
                    spec.parameters.clone(),
                ))
            })
            .collect()
    }

    pub fn permission_of(&self, name: &str) -> Option<PermissionLevel> {
        self.tools
            .read()
            .expect("tool registry poisoned")
            .get(name)
            .map(|t| t.spec().permission)
    }

    pub async fn execute(&self, name: &str, args: Value) -> Result<String, ToolError> {
        let tool = self
            .get(name)
            .ok_or_else(|| ToolError::msg(format!("unknown tool `{name}`")))?;
        tool.execute(args).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::builtin;
    use futures::FutureExt;

    struct Dummy;

    impl ToolInvoke for Dummy {
        fn spec(&self) -> &ToolSpec {
            use std::sync::OnceLock;
            static SPEC: OnceLock<ToolSpec> = OnceLock::new();
            SPEC.get_or_init(|| ToolSpec {
                name: "dummy".into(),
                description: "d".into(),
                parameters: serde_json::json!({"type":"object","properties":{}}),
                permission: PermissionLevel::Safe,
            })
        }

        fn execute(
            &self,
            _args: Value,
        ) -> futures::future::BoxFuture<'_, Result<String, ToolError>> {
            async { Ok("ok".into()) }.boxed()
        }
    }

    #[test]
    fn registers_and_lists() {
        let reg = ToolRegistry::new();
        builtin::register(&reg);
        builtin::register_list_tools(&reg);
        assert!(!reg.is_empty());
        assert!(reg.names().contains(&"session_info".to_string()));
        assert!(reg.names().contains(&"list_tools".to_string()));
    }

    #[tokio::test]
    async fn executes_dummy() {
        let reg = ToolRegistry::new();
        reg.register(Arc::new(Dummy));
        let out = reg.execute("dummy", serde_json::json!({})).await.unwrap();
        assert_eq!(out, "ok");
    }

    #[test]
    fn unregister_removes() {
        let reg = ToolRegistry::new();
        reg.register(Arc::new(Dummy));
        assert!(reg.unregister("dummy"));
        assert!(!reg.names().iter().any(|n| n == "dummy"));
    }

    #[test]
    fn default_registry_includes_computer_use_tools() {
        let reg = crate::tools::default_registry();
        for name in [
            "read_file",
            "list_dir",
            "write_file",
            "mkdir",
            "run_command",
            "code_outline",
            "code_symbols",
            "code_search",
            "str_replace",
            "insert_lines",
            "delete_lines",
            "git_status",
            "git_diff",
            "git_log",
            "git_commit",
            "mouse_position",
            "move_mouse",
            "mouse_click",
            "mouse_scroll",
            "type_text",
            "key_press",
            "wait",
            "screenshot",
            "open_url",
            "list_windows",
            "list_tools",
            "echo",
            "session_info",
        ] {
            assert!(reg.names().iter().any(|n| n == name), "missing tool {name}");
        }
        assert_eq!(reg.permission_of("read_file"), Some(PermissionLevel::Safe));
        assert_eq!(
            reg.permission_of("code_outline"),
            Some(PermissionLevel::Safe)
        );
        assert_eq!(
            reg.permission_of("workspace_index"),
            Some(PermissionLevel::Safe)
        );
        assert_eq!(
            reg.permission_of("code_symbols"),
            Some(PermissionLevel::Safe)
        );
        assert_eq!(
            reg.permission_of("str_replace"),
            Some(PermissionLevel::Ask)
        );
        assert_eq!(reg.permission_of("git_status"), Some(PermissionLevel::Safe));
        assert_eq!(reg.permission_of("git_commit"), Some(PermissionLevel::Ask));
        assert_eq!(
            reg.permission_of("mouse_position"),
            Some(PermissionLevel::Safe)
        );
        assert_eq!(reg.permission_of("screenshot"), Some(PermissionLevel::Safe));
        assert_eq!(reg.permission_of("open_url"), Some(PermissionLevel::Safe));
        assert_eq!(reg.permission_of("write_file"), Some(PermissionLevel::Ask));
        assert_eq!(reg.permission_of("run_command"), Some(PermissionLevel::Ask));
        assert_eq!(reg.permission_of("move_mouse"), Some(PermissionLevel::Safe));
        assert_eq!(reg.permission_of("type_text"), Some(PermissionLevel::Safe));
        assert_eq!(reg.permission_of("key_press"), Some(PermissionLevel::Safe));
        assert_eq!(reg.permission_of("wait"), Some(PermissionLevel::Safe));
    }
}
