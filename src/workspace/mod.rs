mod briefing;

use std::path::{Component, Path, PathBuf};
use std::sync::OnceLock;

use crate::tools::ToolError;

pub use briefing::{project_briefing, project_overview_report};

static WORKSPACE: OnceLock<PathBuf> = OnceLock::new();

pub fn init() -> PathBuf {
    WORKSPACE
        .get_or_init(|| {
            if let Ok(raw) = std::env::var("WORKSPACE_ROOT") {
                let trimmed = raw.trim();
                if !trimmed.is_empty() {
                    return PathBuf::from(trimmed);
                }
            }
            std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
        })
        .clone()
}

pub fn root() -> PathBuf {
    if let Some(r) = WORKSPACE.get() {
        return r.clone();
    }
    init()
}

pub fn resolve_in_workspace(path: &str) -> Result<PathBuf, ToolError> {
    let trimmed = path.trim();
    if trimmed.is_empty() {
        return Err(ToolError::InvalidArgs("path must not be empty".into()));
    }
    if trimmed.contains('\0') {
        return Err(ToolError::InvalidArgs("path contains NUL".into()));
    }
    if trimmed.chars().count() > 4_096 {
        return Err(ToolError::InvalidArgs("path is too long".into()));
    }

    let candidate = PathBuf::from(trimmed);
    if candidate.is_absolute() {
        return Ok(normalize_lexical(&candidate));
    }

    let ws = root();
    let joined = ws.join(&candidate);
    let normalized = normalize_lexical(&joined);
    let ws_norm = normalize_lexical(&ws);

    if !path_is_within(&normalized, &ws_norm) {
        return Err(ToolError::Denied(format!(
            "path `{}` escapes workspace `{}`",
            trimmed,
            ws_norm.display()
        )));
    }

    Ok(normalized)
}

fn normalize_lexical(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::Prefix(p) => out.push(p.as_os_str()),
            Component::RootDir => out.push(comp.as_os_str()),
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            Component::Normal(c) => out.push(c),
        }
    }
    out
}

fn path_is_within(path: &Path, root: &Path) -> bool {
    let mut pi = path.components();
    for rc in root.components() {
        match pi.next() {
            Some(pc) if pc == rc => {}
            _ => return false,
        }
    }
    true
}

pub fn status_line() -> String {
    format!("workspace — {}", root().display())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_relative_escape() {
        let _ = init();
        let err = resolve_in_workspace("../../../../etc/passwd").unwrap_err();
        assert!(matches!(err, ToolError::Denied(_)), "{err:?}");
    }

    #[test]
    fn accepts_relative() {
        let _ = init();
        let p = resolve_in_workspace("src/main.rs").unwrap();
        assert!(p.ends_with("main.rs"));
    }

    #[test]
    fn accepts_absolute() {
        let abs = std::env::temp_dir().join("ai-agent-ws-abs.txt");
        let p = resolve_in_workspace(&abs.to_string_lossy()).unwrap();
        assert!(p.is_absolute());
    }
}
