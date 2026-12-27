use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct McpConfigFile {
    #[serde(default, rename = "mcpServers")]
    pub mcp_servers: BTreeMap<String, McpServerConfig>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct McpServerConfig {

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub args: Vec<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub env: BTreeMap<String, String>,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auth_token: Option<String>,

    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub headers: BTreeMap<String, String>,

    #[serde(default = "default_true", rename = "autoConnect")]
    pub auto_connect: bool,

    #[serde(default)]
    pub disabled: bool,
}

fn default_true() -> bool {
    true
}

impl McpServerConfig {
    pub fn validate(&self) -> Result<(), String> {
        let has_cmd = self.command.as_ref().is_some_and(|c| !c.trim().is_empty());
        let has_url = self.url.as_ref().is_some_and(|u| !u.trim().is_empty());
        if has_cmd == has_url {
            return Err("set either `command` (stdio) or `url` (HTTP), not both/neither".into());
        }
        Ok(())
    }
}

pub fn preset(name: &str) -> Option<(String, McpServerConfig)> {
    match name.trim().to_ascii_lowercase().as_str() {
        "github" => Some((
            "github".into(),
            McpServerConfig {
                command: Some("npx".into()),
                args: vec![
                    "-y".into(),
                    "@modelcontextprotocol/server-github".into(),
                ],
                env: BTreeMap::from([(
                    "GITHUB_PERSONAL_ACCESS_TOKEN".into(),
                    "${GITHUB_PERSONAL_ACCESS_TOKEN}".into(),
                )]),
                url: None,
                auth_token: None,
                headers: BTreeMap::new(),
                auto_connect: true,
                disabled: false,
            },
        )),
        "filesystem" => {
            let root = crate::workspace::root()
                .to_string_lossy()
                .to_string();
            Some((
                "filesystem".into(),
                McpServerConfig {
                    command: Some("npx".into()),
                    args: vec![
                        "-y".into(),
                        "@modelcontextprotocol/server-filesystem".into(),
                        root,
                    ],
                    env: BTreeMap::new(),
                    url: None,
                    auth_token: None,
                    headers: BTreeMap::new(),
                    auto_connect: true,
                    disabled: false,
                },
            ))
        }
        "memory" => Some((
            "memory".into(),
            McpServerConfig {
                command: Some("npx".into()),
                args: vec!["-y".into(), "@modelcontextprotocol/server-memory".into()],
                env: BTreeMap::new(),
                url: None,
                auth_token: None,
                headers: BTreeMap::new(),
                auto_connect: true,
                disabled: false,
            },
        )),
        "everything" => Some((
            "everything".into(),
            McpServerConfig {
                command: Some("npx".into()),
                args: vec![
                    "-y".into(),
                    "@modelcontextprotocol/server-everything".into(),
                ],
                env: BTreeMap::new(),
                url: None,
                auth_token: None,
                headers: BTreeMap::new(),
                auto_connect: false,
                disabled: false,
            },
        )),

        "shadcn" | "shadcn-ui" => Some((
            "shadcn".into(),
            McpServerConfig {
                command: Some("npx".into()),
                args: vec!["-y".into(), "shadcn@latest".into(), "mcp".into()],
                env: BTreeMap::new(),
                url: None,
                auth_token: None,
                headers: BTreeMap::new(),
                auto_connect: true,
                disabled: false,
            },
        )),
        _ => None,
    }
}

pub fn preset_names() -> &'static [&'static str] {
    &["github", "shadcn", "filesystem", "memory", "everything"]
}

pub fn config_paths() -> Vec<PathBuf> {
    let mut paths = Vec::new();
    if let Ok(p) = std::env::var("MCP_CONFIG") {
        let trimmed = p.trim();
        if !trimmed.is_empty() {
            paths.push(PathBuf::from(trimmed));
        }
    }
    paths.push(crate::workspace::root().join("mcp.json"));
    paths.push(user_config_dir().join("mcp.json"));
    paths
}

pub fn user_config_dir() -> PathBuf {
    if let Ok(p) = std::env::var("AI_AGENT_CONFIG") {
        let trimmed = p.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed);
        }
    }
    #[cfg(windows)]
    {
        if let Ok(appdata) = std::env::var("APPDATA") {
            return PathBuf::from(appdata).join("ai-computer-agent");
        }
    }
    #[cfg(not(windows))]
    {
        if let Ok(home) = std::env::var("HOME") {
            return PathBuf::from(home)
                .join(".config")
                .join("ai-computer-agent");
        }
    }
    PathBuf::from(".ai-computer-agent")
}

pub fn load() -> (McpConfigFile, Option<PathBuf>) {
    for path in config_paths() {
        if path.is_file() {
            match load_from(&path) {
                Ok(cfg) => return (cfg, Some(path)),
                Err(err) => {
                    tracing::warn!(path = %path.display(), error = %err, "mcp config parse failed");
                }
            }
        }
    }
    (McpConfigFile::default(), None)
}

pub fn load_from(path: &Path) -> anyhow::Result<McpConfigFile> {
    let raw = std::fs::read_to_string(path)?;
    let cfg: McpConfigFile = serde_json::from_str(&raw)?;
    Ok(cfg)
}

pub fn save(path: &Path, cfg: &McpConfigFile) -> anyhow::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let raw = serde_json::to_string_pretty(cfg)?;
    std::fs::write(path, raw + "\n")?;
    Ok(())
}

pub fn expand_env(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let chars: Vec<char> = input.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '$' {
            if i + 1 < chars.len() && chars[i + 1] == '{' {
                if let Some(end) = chars[i + 2..].iter().position(|&c| c == '}') {
                    let name: String = chars[i + 2..i + 2 + end].iter().collect();
                    let val = std::env::var(&name).unwrap_or_default();
                    out.push_str(&val);
                    i += 3 + end;
                    continue;
                }
            } else if i + 1 < chars.len()
                && (chars[i + 1].is_ascii_alphabetic() || chars[i + 1] == '_')
            {
                let start = i + 1;
                let mut end = start;
                while end < chars.len()
                    && (chars[end].is_ascii_alphanumeric() || chars[end] == '_')
                {
                    end += 1;
                }
                let name: String = chars[start..end].iter().collect();
                let val = std::env::var(&name).unwrap_or_default();
                out.push_str(&val);
                i = end;
                continue;
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

pub fn expand_map(map: &BTreeMap<String, String>) -> BTreeMap<String, String> {
    map.iter()
        .map(|(k, v)| (k.clone(), expand_env(v)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expands_braced_env() {
        std::env::set_var("MCP_TEST_TOKEN", "abc123");
        assert_eq!(expand_env("tok=${MCP_TEST_TOKEN}"), "tok=abc123");
        std::env::remove_var("MCP_TEST_TOKEN");
    }

    #[test]
    fn github_preset_exists() {
        let (id, cfg) = preset("github").unwrap();
        assert_eq!(id, "github");
        assert!(cfg.command.as_deref() == Some("npx"));
        cfg.validate().unwrap();
    }

    #[test]
    fn shadcn_preset_exists() {
        let (id, cfg) = preset("shadcn").unwrap();
        assert_eq!(id, "shadcn");
        assert_eq!(preset("shadcn-ui").unwrap().0, "shadcn");
        assert_eq!(
            cfg.args,
            vec![
                "-y".to_string(),
                "shadcn@latest".to_string(),
                "mcp".to_string()
            ]
        );
        cfg.validate().unwrap();
    }

    #[test]
    fn rejects_empty_server() {
        let cfg = McpServerConfig {
            command: None,
            args: vec![],
            env: BTreeMap::new(),
            url: None,
            auth_token: None,
            headers: BTreeMap::new(),
            auto_connect: true,
            disabled: false,
        };
        assert!(cfg.validate().is_err());
    }
}
