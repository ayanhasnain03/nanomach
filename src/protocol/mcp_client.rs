use std::collections::HashMap;
use std::process::Stdio;
use std::sync::Arc;

use futures::FutureExt;
use rmcp::model::{CallToolRequestParams, ContentBlock, Tool as McpToolMeta};
use rmcp::service::RunningService;
use rmcp::transport::streamable_http_client::StreamableHttpClientTransportConfig;
use rmcp::transport::{ConfigureCommandExt, StreamableHttpClientTransport, TokioChildProcess};
use rmcp::{Peer, RoleClient, ServiceExt};
use serde_json::{Map, Value};
use tokio::process::Command;
use tokio::sync::Mutex;

use super::mcp_config::{
    self, expand_env, expand_map, preset, preset_names, McpConfigFile, McpServerConfig,
};
use crate::tools::{PermissionLevel, ToolError, ToolInvoke, ToolRegistry, ToolSpec};

type ClientService = RunningService<RoleClient, ()>;

struct LiveServer {

    _service: ClientService,
    tool_names: Vec<String>,
    transport: String,
}

pub struct McpHub {
    config: McpConfigFile,
    config_path: Option<std::path::PathBuf>,
    live: HashMap<String, LiveServer>,
}

impl McpHub {
    pub fn load() -> Self {
        let (config, config_path) = mcp_config::load();
        Self {
            config,
            config_path,
            live: HashMap::new(),
        }
    }

    pub fn config_path_display(&self) -> String {
        self.config_path
            .as_ref()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| {
                format!(
                    "(none yet — will write {})",
                    mcp_config::user_config_dir().join("mcp.json").display()
                )
            })
    }

    pub async fn bootstrap(&mut self, registry: &ToolRegistry) -> String {
        let mut ok = Vec::new();
        let mut skip = Vec::new();
        let mut fail = Vec::new();

        let ids: Vec<String> = self.config.mcp_servers.keys().cloned().collect();
        if ids.is_empty() {
            return format!(
                "mcp client — no servers in config · path {} · /mcp add github · /mcp presets",
                self.config_path_display()
            );
        }

        for id in ids {
            let Some(cfg) = self.config.mcp_servers.get(&id).cloned() else {
                continue;
            };
            if cfg.disabled {
                skip.push(format!("{id}(disabled)"));
                continue;
            }
            if !cfg.auto_connect {
                skip.push(format!("{id}(manual)"));
                continue;
            }
            match self.connect_one(&id, &cfg, registry).await {
                Ok(n) => ok.push(format!("{id}({n})")),
                Err(err) => fail.push(format!("{id}: {err}")),
            }
        }

        let mut parts = Vec::new();
        if !ok.is_empty() {
            parts.push(format!("connected {}", ok.join(", ")));
        }
        if !skip.is_empty() {
            parts.push(format!("skipped {}", skip.join(", ")));
        }
        if !fail.is_empty() {
            parts.push(format!("failed {}", fail.join(" | ")));
        }
        if parts.is_empty() {
            parts.push("idle".into());
        }
        format!("mcp client — {}", parts.join(" · "))
    }

    pub async fn connect_named(
        &mut self,
        id: &str,
        registry: &ToolRegistry,
    ) -> Result<String, String> {
        let id = id.trim();
        if id.is_empty() {
            return Err("usage: /mcp connect <name>".into());
        }
        if self.live.contains_key(id) {
            return Ok(format!("mcp `{id}` already connected"));
        }

        let cfg = if let Some(c) = self.config.mcp_servers.get(id).cloned() {
            c
        } else if let Some((preset_id, preset_cfg)) = preset(id) {
            self.config.mcp_servers.insert(preset_id, preset_cfg.clone());
            self.persist()?;
            preset_cfg
        } else {
            return Err(format!(
                "unknown server `{id}` — add to mcp.json or `/mcp add {}` / `/mcp presets`",
                id
            ));
        };

        if cfg.disabled {
            return Err(format!("server `{id}` is disabled in config"));
        }

        let n = self.connect_one(id, &cfg, registry).await?;
        Ok(format!(
            "mcp connected `{id}` — {n} tools (prefixed `{id}__*`)"
        ))
    }

    pub async fn disconnect_named(
        &mut self,
        id: &str,
        registry: &ToolRegistry,
    ) -> Result<String, String> {
        let id = id.trim();
        let Some(live) = self.live.remove(id) else {
            return Err(format!("mcp `{id}` is not connected"));
        };
        for name in &live.tool_names {
            registry.unregister(name);
        }
        drop(live);
        Ok(format!("mcp disconnected `{id}`"))
    }

    pub async fn reload(&mut self, registry: &ToolRegistry) -> String {
        let connected: Vec<String> = self.live.keys().cloned().collect();
        for id in &connected {
            let _ = self.disconnect_named(id, registry).await;
        }
        let (config, path) = mcp_config::load();
        self.config = config;
        self.config_path = path;
        self.bootstrap(registry).await
    }

    pub fn add_preset(&mut self, name: &str) -> Result<String, String> {
        let Some((id, cfg)) = preset(name) else {
            return Err(format!(
                "unknown preset `{name}` — try: {}",
                preset_names().join(", ")
            ));
        };
        if self.config.mcp_servers.contains_key(&id) {
            return Ok(format!("preset `{id}` already in config ({})", self.config_path_display()));
        }
        self.config.mcp_servers.insert(id.clone(), cfg);
        self.persist()?;
        Ok(format!(
            "added preset `{id}` → {} · /mcp connect {id}",
            self.config_path_display()
        ))
    }

    pub fn status_text(&self) -> String {
        let mut lines = Vec::new();
        lines.push(format!(
            "mcp client — config {} · {} live / {} configured",
            self.config_path_display(),
            self.live.len(),
            self.config.mcp_servers.len()
        ));
        lines.push(format!(
            "  also: `ai-computer-agent --mcp` exposes native tools as an MCP server"
        ));

        if self.config.mcp_servers.is_empty() {
            lines.push("  (empty) /mcp presets · /mcp add github".into());
        }

        for (id, cfg) in &self.config.mcp_servers {
            let state = if let Some(live) = self.live.get(id) {
                format!("UP {} tools via {}", live.tool_names.len(), live.transport)
            } else if cfg.disabled {
                "disabled".into()
            } else if cfg.auto_connect {
                "down (auto)".into()
            } else {
                "down (manual)".into()
            };
            let kind = if cfg.url.is_some() {
                "http"
            } else {
                cfg.command.as_deref().unwrap_or("stdio")
            };
            lines.push(format!("  · {id} [{kind}] — {state}"));
        }

        lines.push(format!(
            "commands: /mcp list|presets|add <p>|connect <n>|disconnect <n>|reload|help"
        ));
        lines.join("\n")
    }

    pub fn list_text(&self) -> String {
        if self.config.mcp_servers.is_empty() {
            return "mcp list — empty ( /mcp add github )".into();
        }
        let rows: Vec<String> = self
            .config
            .mcp_servers
            .iter()
            .map(|(id, cfg)| {
                let flag = if self.live.contains_key(id) {
                    "UP"
                } else if cfg.disabled {
                    "OFF"
                } else {
                    "—"
                };
                format!("{flag} {id}")
            })
            .collect();
        format!("mcp list — {}", rows.join(" · "))
    }

    pub fn presets_text() -> String {
        format!(
            "mcp presets — {} · /mcp add <name> then /mcp connect <name>",
            preset_names().join(", ")
        )
    }

    pub fn help_text() -> String {
        [
            "mcp help",
            "  /mcp                 status (client + server hint)",
            "  /mcp list            configured servers",
            "  /mcp presets         built-in presets (github, …)",
            "  /mcp add <preset>    write preset into mcp.json",
            "  /mcp connect <name>  spawn/connect & register tools",
            "  /mcp disconnect <n>  drop connection & unregister",
            "  /mcp reload          re-read config + reconnect autos",
            "",
            "config: workspace mcp.json or %APPDATA%/ai-computer-agent/mcp.json",
            "        (or MCP_CONFIG=/path/to/mcp.json)",
            "github: set GITHUB_PERSONAL_ACCESS_TOKEN then /mcp add github && /mcp connect github",
            "shadcn: /mcp add shadcn && /mcp connect shadcn  (needs Node + project components.json)",
        ]
        .join("\n")
    }

    pub async fn handle_command(
        &mut self,
        args: &[String],
        registry: &ToolRegistry,
    ) -> String {
        let sub = args.first().map(|s| s.as_str()).unwrap_or("");
        match sub {
            "" | "status" => self.status_text(),
            "help" | "?" => Self::help_text(),
            "list" | "ls" => self.list_text(),
            "presets" | "preset" => Self::presets_text(),
            "add" => match args.get(1) {
                Some(name) => self.add_preset(name).unwrap_or_else(|e| e),
                None => {
                    "usage: /mcp add <preset>  (github|shadcn|filesystem|memory|everything)".into()
                }
            },
            "connect" | "on" => match args.get(1) {
                Some(name) => self
                    .connect_named(name, registry)
                    .await
                    .unwrap_or_else(|e| e),
                None => "usage: /mcp connect <name>".into(),
            },
            "disconnect" | "off" => match args.get(1) {
                Some(name) => self
                    .disconnect_named(name, registry)
                    .await
                    .unwrap_or_else(|e| e),
                None => "usage: /mcp disconnect <name>".into(),
            },
            "reload" => self.reload(registry).await,
            other => format!("unknown /mcp `{other}` — try /mcp help"),
        }
    }

    fn persist(&mut self) -> Result<(), String> {
        let path = self.config_path.clone().unwrap_or_else(|| {
            mcp_config::user_config_dir().join("mcp.json")
        });
        mcp_config::save(&path, &self.config).map_err(|e| e.to_string())?;
        self.config_path = Some(path);
        Ok(())
    }

    async fn connect_one(
        &mut self,
        id: &str,
        cfg: &McpServerConfig,
        registry: &ToolRegistry,
    ) -> Result<usize, String> {
        cfg.validate()?;
        let (service, transport_label) = spawn_client(cfg).await?;
        let peer = service.peer().clone();
        let tools = peer
            .list_all_tools()
            .await
            .map_err(|e| format!("list_tools: {e}"))?;

        let mut tool_names = Vec::new();
        for meta in tools {
            let remote_name = meta.name.to_string();
            let local_name = prefixed_name(id, &remote_name);
            let tool = Arc::new(RemoteMcpTool::new(
                id.to_string(),
                remote_name,
                local_name.clone(),
                meta,
                peer.clone(),
            ));
            registry.register(tool);
            tool_names.push(local_name);
        }

        self.live.insert(
            id.to_string(),
            LiveServer {
                _service: service,
                tool_names: tool_names.clone(),
                transport: transport_label,
            },
        );
        Ok(tool_names.len())
    }
}

pub type SharedMcpHub = Arc<Mutex<McpHub>>;

pub fn new_shared_hub() -> SharedMcpHub {
    Arc::new(Mutex::new(McpHub::load()))
}

fn prefixed_name(server: &str, tool: &str) -> String {
    let s = sanitize(server);
    let t = sanitize(tool);
    format!("{s}__{t}")
}

fn sanitize(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for c in raw.chars() {
        if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
            out.push(c);
        } else {
            out.push('_');
        }
    }
    if out.is_empty() {
        "tool".into()
    } else {
        out
    }
}

async fn spawn_client(cfg: &McpServerConfig) -> Result<(ClientService, String), String> {
    if let Some(url) = cfg.url.as_ref().map(|u| expand_env(u)) {
        let mut http_cfg = StreamableHttpClientTransportConfig::with_uri(url.clone());
        if let Some(token) = cfg.auth_token.as_ref() {
            let tok = expand_env(token);
            if !tok.is_empty() {
                http_cfg = http_cfg.auth_header(tok);
            }
        }
        let transport = StreamableHttpClientTransport::from_config(http_cfg);
        let service = ()
            .serve(transport)
            .await
            .map_err(|e| format!("http connect: {e}"))?;
        return Ok((service, format!("http:{url}")));
    }

    let command = cfg
        .command
        .as_ref()
        .map(|c| expand_env(c))
        .ok_or_else(|| "missing command".to_string())?;
    let args: Vec<String> = cfg.args.iter().map(|a| expand_env(a)).collect();
    let env = expand_map(&cfg.env);

    let program = resolve_program(&command);
    let mut cmd = Command::new(&program);
    cmd.kill_on_drop(true);

    cmd.current_dir(crate::workspace::root());
    let cmd = cmd.configure(|c| {
        for a in &args {
            c.arg(a);
        }
        for (k, v) in &env {
            c.env(k, v);
        }
    });

    let (transport, _stderr) = TokioChildProcess::builder(cmd)
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("spawn `{program}`: {e}"))?;

    let service = ()
        .serve(transport)
        .await
        .map_err(|e| format!("mcp handshake `{program}`: {e}"))?;

    Ok((service, format!("stdio:{program}")))
}

fn resolve_program(command: &str) -> String {
    #[cfg(windows)]
    {
        match command.to_ascii_lowercase().as_str() {
            "npx" => "npx.cmd".into(),
            "npm" => "npm.cmd".into(),
            "pnpm" => "pnpm.cmd".into(),
            "yarn" => "yarn.cmd".into(),
            other => other.to_string(),
        }
    }
    #[cfg(not(windows))]
    {
        command.to_string()
    }
}

struct RemoteMcpTool {
    spec: ToolSpec,
    remote_name: String,
    peer: Peer<RoleClient>,
}

impl RemoteMcpTool {
    fn new(
        server_id: String,
        remote_name: String,
        local_name: String,
        meta: McpToolMeta,
        peer: Peer<RoleClient>,
    ) -> Self {
        let description = meta
            .description
            .as_ref()
            .map(|d| d.to_string())
            .unwrap_or_else(|| format!("MCP tool `{remote_name}` from `{server_id}`"));
        let description = format!("[mcp:{server_id}] {description}");

        let parameters = Value::Object((*meta.input_schema).clone());
        let permission = permission_for(&meta);

        Self {
            spec: ToolSpec {
                name: local_name,
                description,
                parameters,
                permission,
            },
            remote_name,
            peer,
        }
    }
}

fn permission_for(meta: &McpToolMeta) -> PermissionLevel {
    if meta
        .annotations
        .as_ref()
        .and_then(|a| a.read_only_hint)
        .unwrap_or(false)
    {
        PermissionLevel::Safe
    } else {
        PermissionLevel::Ask
    }
}

impl ToolInvoke for RemoteMcpTool {
    fn spec(&self) -> &ToolSpec {
        &self.spec
    }

    fn execute(&self, args: Value) -> futures::future::BoxFuture<'_, Result<String, ToolError>> {
        let remote_name = self.remote_name.clone();
        let peer = self.peer.clone();
        async move {
            let map: Map<String, Value> = match args {
                Value::Object(m) => m,
                Value::Null => Map::new(),
                other => {
                    return Err(ToolError::InvalidArgs(format!(
                        "MCP tools expect a JSON object, got {other}"
                    )));
                }
            };
            let params = CallToolRequestParams::new(remote_name).with_arguments(map);
            let result = peer
                .call_tool(params)
                .await
                .map_err(|e| ToolError::msg(format!("mcp call failed: {e}")))?;
            format_result(&result)
        }
        .boxed()
    }
}

fn format_result(result: &rmcp::model::CallToolResult) -> Result<String, ToolError> {
    let mut parts = Vec::new();
    for block in &result.content {
        match block {
            ContentBlock::Text(t) => parts.push(t.text.clone()),
            ContentBlock::Image(i) => {
                parts.push(format!("[image {} len={}]", i.mime_type, i.data.len()))
            }
            ContentBlock::Audio(a) => {
                parts.push(format!("[audio {} len={}]", a.mime_type, a.data.len()))
            }
            ContentBlock::ResourceLink(link) => {
                parts.push(format!("[resource_link {} {}]", link.uri, link.name));
            }
            ContentBlock::Resource(res) => {
                let text = res.get_text();
                if text.is_empty() {
                    parts.push("[resource]".into());
                } else {
                    parts.push(text);
                }
            }
            _ => parts.push("[content]".into()),
        }
    }
    if let Some(sc) = &result.structured_content {
        if !sc.is_null() {
            parts.push(sc.to_string());
        }
    }
    let text = if parts.is_empty() {
        "(empty mcp result)".into()
    } else {
        parts.join("\n")
    };
    if result.is_error == Some(true) {
        Err(ToolError::msg(text))
    } else {
        Ok(text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefixes_and_sanitizes() {
        assert_eq!(prefixed_name("github", "create_issue"), "github__create_issue");
        assert_eq!(prefixed_name("my srv", "a/b"), "my_srv__a_b");
    }
}
