use std::path::{Path, PathBuf};

use super::traits::ToolError;
use crate::workspace;

const MAX_PATH_CHARS: usize = 4_096;

pub fn resolve_path(path: &str) -> Result<PathBuf, ToolError> {
    let trimmed = path.trim();
    if trimmed.is_empty() {
        return Err(ToolError::InvalidArgs("path must not be empty".into()));
    }
    if trimmed.contains('\0') {
        return Err(ToolError::InvalidArgs("path contains NUL".into()));
    }
    if trimmed.chars().count() > MAX_PATH_CHARS {
        return Err(ToolError::InvalidArgs("path is too long".into()));
    }
    workspace::resolve_in_workspace(trimmed)
}

pub fn display_path(path: &Path) -> String {
    let ws = workspace::root();
    if let Ok(rel) = path.strip_prefix(&ws) {
        return rel.display().to_string();
    }
    path.display().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_empty_and_nul() {
        assert!(resolve_path("").is_err());
        assert!(resolve_path("a\0b").is_err());
    }

    #[test]
    fn relative_joins_workspace() {
        let p = resolve_path("foo.txt").unwrap();
        assert!(p.is_absolute());
        assert!(p.ends_with("foo.txt"));
    }
}
