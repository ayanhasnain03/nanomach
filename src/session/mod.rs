use std::fs;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::workspace;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SavedMessage {
    pub role: String,
    pub content: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionSnapshot {
    pub id: String,
    pub model: String,
    pub created_at: String,
    pub messages: Vec<SavedMessage>,
}

fn sessions_dir() -> PathBuf {
    workspace::root().join(".ai-agent").join("sessions")
}

fn ensure_dir() -> std::io::Result<PathBuf> {
    let dir = sessions_dir();
    fs::create_dir_all(&dir)?;
    Ok(dir)
}

pub fn save(snapshot: &SessionSnapshot) -> Result<PathBuf, String> {
    let dir = ensure_dir().map_err(|e| e.to_string())?;
    let path = dir.join(format!("{}.json", sanitize(&snapshot.id)));
    let json = serde_json::to_string_pretty(snapshot).map_err(|e| e.to_string())?;
    fs::write(&path, json).map_err(|e| e.to_string())?;
    Ok(path)
}

pub fn load(id: &str) -> Result<SessionSnapshot, String> {
    let path = sessions_dir().join(format!("{}.json", sanitize(id)));
    let raw = fs::read_to_string(&path).map_err(|e| format!("load {}: {e}", path.display()))?;
    serde_json::from_str(&raw).map_err(|e| e.to_string())
}

pub fn list() -> Result<Vec<String>, String> {
    let dir = sessions_dir();
    if !dir.exists() {
        return Ok(Vec::new());
    }
    let mut ids = Vec::new();
    for entry in fs::read_dir(&dir).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if let Some(stem) = name.strip_suffix(".json") {
            ids.push(stem.to_string());
        }
    }
    ids.sort();
    Ok(ids)
}

fn sanitize(id: &str) -> String {
    id.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

pub fn new_id() -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    format!("session-{secs}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_sanitize() {
        assert_eq!(sanitize("ab/cd"), "ab_cd");
    }
}
