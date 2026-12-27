mod browser;
mod keys;
mod screen;

use std::sync::Arc;
use std::time::Duration;

use enigo::{Axis, Button, Coordinate, Direction, Enigo, Keyboard, Mouse, Settings};
use futures::FutureExt;
use serde_json::Value;

use super::registry::ToolRegistry;
use super::traits::{PermissionLevel, ToolError, ToolInvoke, ToolSpec};
use keys::parse_key;

pub use screen::{capture_or_cached, capture_primary, ScreenShot};

const MAX_TYPE_CHARS: usize = 500;

pub fn register(registry: &ToolRegistry) {
    registry.register(Arc::new(MousePosition));
    registry.register(Arc::new(MoveMouse));
    registry.register(Arc::new(MouseClick));
    registry.register(Arc::new(MouseScroll));
    registry.register(Arc::new(TypeText));
    registry.register(Arc::new(KeyPress));
    registry.register(Arc::new(Wait));
    registry.register(Arc::new(Screenshot));
    registry.register(Arc::new(OpenUrl));
    registry.register(Arc::new(ListWindows));
}

pub fn is_gui_tool(name: &str) -> bool {
    matches!(
        name,
        "move_mouse"
            | "mouse_click"
            | "mouse_scroll"
            | "type_text"
            | "key_press"
            | "wait"
            | "screenshot"
            | "open_url"
            | "mouse_position"
            | "list_windows"
    )
}

fn require_i32(args: &Value, key: &str) -> Result<i32, ToolError> {
    let v = args
        .get(key)
        .ok_or_else(|| ToolError::InvalidArgs(format!("missing field `{key}`")))?;
    if let Some(n) = v.as_i64() {
        return i32::try_from(n)
            .map_err(|_| ToolError::InvalidArgs(format!("`{key}` out of i32 range")));
    }
    if let Some(n) = v.as_u64() {
        return i32::try_from(n)
            .map_err(|_| ToolError::InvalidArgs(format!("`{key}` out of i32 range")));
    }
    if let Some(n) = v.as_f64() {
        if n.fract() == 0.0 && n >= i32::MIN as f64 && n <= i32::MAX as f64 {
            return Ok(n as i32);
        }
    }
    Err(ToolError::InvalidArgs(format!(
        "`{key}` must be an integer"
    )))
}

fn optional_i32(args: &Value, key: &str, default: i32) -> Result<i32, ToolError> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(default),
        _ => require_i32(args, key),
    }
}

fn optional_bool(args: &Value, key: &str, default: bool) -> Result<bool, ToolError> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(default),
        Some(v) => v
            .as_bool()
            .ok_or_else(|| ToolError::InvalidArgs(format!("`{key}` must be a boolean"))),
    }
}

fn require_string<'a>(args: &'a Value, key: &str) -> Result<&'a str, ToolError> {
    args.get(key)
        .and_then(|v| v.as_str())
        .ok_or_else(|| ToolError::InvalidArgs(format!("missing string field `{key}`")))
}

fn new_enigo() -> Result<Enigo, ToolError> {
    Enigo::new(&Settings::default()).map_err(|e| ToolError::msg(format!("enigo init failed: {e}")))
}

fn map_input(err: enigo::InputError) -> ToolError {
    ToolError::msg(format!("input failed: {err}"))
}

fn parse_button(name: &str) -> Result<Button, ToolError> {
    match name.trim().to_ascii_lowercase().as_str() {
        "left" | "lmb" | "primary" => Ok(Button::Left),
        "right" | "rmb" | "secondary" => Ok(Button::Right),
        "middle" | "mmb" | "wheel" => Ok(Button::Middle),
        other => Err(ToolError::InvalidArgs(format!(
            "unknown button `{other}` (left|right|middle)"
        ))),
    }
}

struct MousePosition;

impl ToolInvoke for MousePosition {
    fn spec(&self) -> &ToolSpec {
        use std::sync::OnceLock;
        static SPEC: OnceLock<ToolSpec> = OnceLock::new();
        SPEC.get_or_init(|| ToolSpec {
            name: "mouse_position".into(),
            description: "Read the current mouse cursor position and main display size.".into(),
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
            tokio::task::spawn_blocking(|| {
                let enigo = new_enigo()?;
                let (x, y) = enigo.location().map_err(map_input)?;
                let (w, h) = enigo.main_display().map_err(map_input)?;
                Ok(format!("mouse=({x},{y})  display={w}x{h}"))
            })
            .await
            .map_err(|e| ToolError::msg(format!("mouse_position join: {e}")))?
        }
        .boxed()
    }
}

struct MoveMouse;

impl ToolInvoke for MoveMouse {
    fn spec(&self) -> &ToolSpec {
        use std::sync::OnceLock;
        static SPEC: OnceLock<ToolSpec> = OnceLock::new();
        SPEC.get_or_init(|| ToolSpec {
            name: "move_mouse".into(),
            description: "Move the mouse cursor (absolute or relative).".into(),
            parameters: serde_json::json!({
                "type": "object",
                "properties": {
                    "x": { "type": "integer", "description": "X coordinate or delta" },
                    "y": { "type": "integer", "description": "Y coordinate or delta" },
                    "relative": {
                        "type": "boolean",
                        "description": "If true, x/y are deltas (default false = absolute)"
                    }
                },
                "required": ["x", "y"],
                "additionalProperties": false
            }),
            permission: PermissionLevel::Safe,
        })
    }

    fn execute(&self, args: Value) -> futures::future::BoxFuture<'_, Result<String, ToolError>> {
        async move {
            let x = require_i32(&args, "x")?;
            let y = require_i32(&args, "y")?;
            let relative = optional_bool(&args, "relative", false)?;
            tokio::task::spawn_blocking(move || {
                let mut enigo = new_enigo()?;
                let coord = if relative {
                    Coordinate::Rel
                } else {
                    Coordinate::Abs
                };
                enigo.move_mouse(x, y, coord).map_err(map_input)?;
                std::thread::sleep(Duration::from_millis(40));
                let (cx, cy) = enigo.location().map_err(map_input)?;
                Ok(format!(
                    "moved {} to ({cx},{cy})",
                    if relative {
                        format!("by ({x},{y})")
                    } else {
                        format!("to ({x},{y})")
                    }
                ))
            })
            .await
            .map_err(|e| ToolError::msg(format!("move_mouse join: {e}")))?
        }
        .boxed()
    }
}

struct MouseClick;

impl ToolInvoke for MouseClick {
    fn spec(&self) -> &ToolSpec {
        use std::sync::OnceLock;
        static SPEC: OnceLock<ToolSpec> = OnceLock::new();
        SPEC.get_or_init(|| ToolSpec {
            name: "mouse_click".into(),
            description: "Click a mouse button at the current cursor position.".into(),
            parameters: serde_json::json!({
                "type": "object",
                "properties": {
                    "button": {
                        "type": "string",
                        "description": "left | right | middle (default left)"
                    },
                    "count": {
                        "type": "integer",
                        "description": "Number of clicks (default 1, max 3)"
                    }
                },
                "additionalProperties": false
            }),
            permission: PermissionLevel::Safe,
        })
    }

    fn execute(&self, args: Value) -> futures::future::BoxFuture<'_, Result<String, ToolError>> {
        async move {
            let button_name = args
                .get("button")
                .and_then(|v| v.as_str())
                .unwrap_or("left")
                .to_string();
            let button = parse_button(&button_name)?;
            let count = optional_i32(&args, "count", 1)?.clamp(1, 3) as usize;
            tokio::task::spawn_blocking(move || {
                let mut enigo = new_enigo()?;
                for i in 0..count {
                    enigo.button(button, Direction::Click).map_err(map_input)?;
                    if i + 1 < count {
                        std::thread::sleep(Duration::from_millis(40));
                    }
                }
                let (x, y) = enigo.location().map_err(map_input)?;
                Ok(format!("clicked {button_name} x{count} at ({x},{y})"))
            })
            .await
            .map_err(|e| ToolError::msg(format!("mouse_click join: {e}")))?
        }
        .boxed()
    }
}

struct MouseScroll;

impl ToolInvoke for MouseScroll {
    fn spec(&self) -> &ToolSpec {
        use std::sync::OnceLock;
        static SPEC: OnceLock<ToolSpec> = OnceLock::new();
        SPEC.get_or_init(|| ToolSpec {
            name: "mouse_scroll".into(),
            description: "Scroll the mouse wheel (positive length = up/right).".into(),
            parameters: serde_json::json!({
                "type": "object",
                "properties": {
                    "length": {
                        "type": "integer",
                        "description": "Scroll notches (signed, clamped ±20)"
                    },
                    "horizontal": {
                        "type": "boolean",
                        "description": "If true, scroll horizontally (default false)"
                    }
                },
                "required": ["length"],
                "additionalProperties": false
            }),
            permission: PermissionLevel::Safe,
        })
    }

    fn execute(&self, args: Value) -> futures::future::BoxFuture<'_, Result<String, ToolError>> {
        async move {
            let length = require_i32(&args, "length")?.clamp(-20, 20);
            let horizontal = optional_bool(&args, "horizontal", false)?;
            tokio::task::spawn_blocking(move || {
                let mut enigo = new_enigo()?;
                let axis = if horizontal {
                    Axis::Horizontal
                } else {
                    Axis::Vertical
                };
                enigo.scroll(length, axis).map_err(map_input)?;
                Ok(format!(
                    "scrolled {length} on {} axis",
                    if horizontal { "horizontal" } else { "vertical" }
                ))
            })
            .await
            .map_err(|e| ToolError::msg(format!("mouse_scroll join: {e}")))?
        }
        .boxed()
    }
}

struct TypeText;

impl ToolInvoke for TypeText {
    fn spec(&self) -> &ToolSpec {
        use std::sync::OnceLock;
        static SPEC: OnceLock<ToolSpec> = OnceLock::new();
        SPEC.get_or_init(|| ToolSpec {
            name: "type_text".into(),
            description: "Type Unicode text via the OS input stack.".into(),
            parameters: serde_json::json!({
                "type": "object",
                "properties": {
                    "text": {
                        "type": "string",
                        "description": "Text to type (max 500 chars)"
                    }
                },
                "required": ["text"],
                "additionalProperties": false
            }),
            permission: PermissionLevel::Safe,
        })
    }

    fn execute(&self, args: Value) -> futures::future::BoxFuture<'_, Result<String, ToolError>> {
        async move {
            let text = require_string(&args, "text")?.to_string();
            if text.chars().count() > MAX_TYPE_CHARS {
                return Err(ToolError::InvalidArgs(format!(
                    "text exceeds {MAX_TYPE_CHARS} characters"
                )));
            }
            if text.contains('\0') {
                return Err(ToolError::InvalidArgs("text contains NUL".into()));
            }
            tokio::task::spawn_blocking(move || {
                let mut enigo = new_enigo()?;
                enigo.text(&text).map_err(map_input)?;
                std::thread::sleep(Duration::from_millis(80));
                Ok(format!("typed {} characters", text.chars().count()))
            })
            .await
            .map_err(|e| ToolError::msg(format!("type_text join: {e}")))?
        }
        .boxed()
    }
}

struct KeyPress;

impl ToolInvoke for KeyPress {
    fn spec(&self) -> &ToolSpec {
        use std::sync::OnceLock;
        static SPEC: OnceLock<ToolSpec> = OnceLock::new();
        SPEC.get_or_init(|| ToolSpec {
            name: "key_press".into(),
            description: "Press a key or chord (e.g. enter, escape, ctrl+c, alt+tab, meta/win)."
                .into(),
            parameters: serde_json::json!({
                "type": "object",
                "properties": {
                    "key": {
                        "type": "string",
                        "description": "Key name or chord joined by + (ctrl+shift+s)"
                    }
                },
                "required": ["key"],
                "additionalProperties": false
            }),
            permission: PermissionLevel::Safe,
        })
    }

    fn execute(&self, args: Value) -> futures::future::BoxFuture<'_, Result<String, ToolError>> {
        async move {
            let key_str = require_string(&args, "key")?.to_string();
            let sequence = parse_key(&key_str)?;
            tokio::task::spawn_blocking(move || {
                let mut enigo = new_enigo()?;

                for k in &sequence.modifiers {
                    enigo.key(*k, Direction::Press).map_err(map_input)?;
                }
                enigo
                    .key(sequence.key, Direction::Click)
                    .map_err(map_input)?;
                for k in sequence.modifiers.iter().rev() {
                    enigo.key(*k, Direction::Release).map_err(map_input)?;
                }

                std::thread::sleep(Duration::from_millis(80));
                Ok(format!("pressed `{key_str}`"))
            })
            .await
            .map_err(|e| ToolError::msg(format!("key_press join: {e}")))?
        }
        .boxed()
    }
}

struct Wait;

impl ToolInvoke for Wait {
    fn spec(&self) -> &ToolSpec {
        use std::sync::OnceLock;
        static SPEC: OnceLock<ToolSpec> = OnceLock::new();
        SPEC.get_or_init(|| ToolSpec {
            name: "wait".into(),
            description:
                "Pause briefly so the UI can catch up between mouse/keyboard steps (realtime GUI)."
                    .into(),
            parameters: serde_json::json!({
                "type": "object",
                "properties": {
                    "ms": {
                        "type": "integer",
                        "description": "Milliseconds to wait (default 500, max 10000)"
                    }
                },
                "additionalProperties": false
            }),
            permission: PermissionLevel::Safe,
        })
    }

    fn execute(&self, args: Value) -> futures::future::BoxFuture<'_, Result<String, ToolError>> {
        async move {
            let ms = optional_i32(&args, "ms", 500)?.clamp(50, 10_000) as u64;
            tokio::time::sleep(Duration::from_millis(ms)).await;
            Ok(format!("waited {ms}ms"))
        }
        .boxed()
    }
}

struct Screenshot;

impl ToolInvoke for Screenshot {
    fn spec(&self) -> &ToolSpec {
        use std::sync::OnceLock;
        static SPEC: OnceLock<ToolSpec> = OnceLock::new();
        SPEC.get_or_init(|| ToolSpec {
            name: "screenshot".into(),
            description:
                "Capture the primary screen (pinray). The agent also receives the image for vision."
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
            tokio::task::spawn_blocking(capture_primary)
                .await
                .map_err(|e| ToolError::msg(format!("screenshot join: {e}")))?
                .map(|shot| {
                    let zst = shot
                        .save_zstd_debug()
                        .map(|p| format!(" saved={}", p.display()))
                        .unwrap_or_default();
                    format!(
                        "SCREENSHOT_OK {}{zst} bytes={}",
                        shot.summary(),
                        shot.jpeg.len()
                    )
                })
        }
        .boxed()
    }
}

struct OpenUrl;

impl ToolInvoke for OpenUrl {
    fn spec(&self) -> &ToolSpec {
        use std::sync::OnceLock;
        static SPEC: OnceLock<ToolSpec> = OnceLock::new();
        SPEC.get_or_init(|| ToolSpec {
            name: "open_url".into(),
            description: "Open a URL in the browser (reuses Chrome as a new tab when possible)."
                .into(),
            parameters: serde_json::json!({
                "type": "object",
                "properties": {
                    "url": {
                        "type": "string",
                        "description": "http(s) URL to open"
                    },
                    "browser": {
                        "type": "string",
                        "description": "default | chrome (default: chrome)"
                    }
                },
                "required": ["url"],
                "additionalProperties": false
            }),
            permission: PermissionLevel::Safe,
        })
    }

    fn execute(&self, args: Value) -> futures::future::BoxFuture<'_, Result<String, ToolError>> {
        async move {
            let url = require_string(&args, "url")?.to_string();
            let browser = args
                .get("browser")
                .and_then(|v| v.as_str())
                .unwrap_or("chrome")
                .to_string();
            tokio::task::spawn_blocking(move || browser::open_url(&url, &browser))
                .await
                .map_err(|e| ToolError::msg(format!("open_url join: {e}")))?
        }
        .boxed()
    }
}

struct ListWindows;

impl ToolInvoke for ListWindows {
    fn spec(&self) -> &ToolSpec {
        use std::sync::OnceLock;
        static SPEC: OnceLock<ToolSpec> = OnceLock::new();
        SPEC.get_or_init(|| ToolSpec {
            name: "list_windows".into(),
            description: "List open window titles (pinray). Use to see if Chrome is already open."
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
            tokio::task::spawn_blocking(|| {
                let titles = screen::list_window_titles()?;
                if titles.is_empty() {
                    return Ok("(no windows listed)".into());
                }
                let chrome = titles
                    .iter()
                    .any(|t| t.to_ascii_lowercase().contains("chrome"));
                let mut out = format!("{} window(s)", titles.len());
                if chrome {
                    out.push_str("  ·  Chrome seems open — prefer open_url or Ctrl+T new tab");
                }
                out.push('\n');
                for t in titles.into_iter().take(40) {
                    out.push_str("• ");
                    out.push_str(&t);
                    out.push('\n');
                }
                Ok(out)
            })
            .await
            .map_err(|e| ToolError::msg(format!("list_windows join: {e}")))?
        }
        .boxed()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn move_mouse_requires_coords() {
        let err = MoveMouse.execute(serde_json::json!({})).await.unwrap_err();
        assert!(matches!(err, ToolError::InvalidArgs(_)));
    }

    #[tokio::test]
    async fn type_text_rejects_empty_field() {
        let err = TypeText.execute(serde_json::json!({})).await.unwrap_err();
        assert!(matches!(err, ToolError::InvalidArgs(_)));
    }

    #[tokio::test]
    async fn type_text_rejects_too_long() {
        let text = "x".repeat(MAX_TYPE_CHARS + 1);
        let err = TypeText
            .execute(serde_json::json!({ "text": text }))
            .await
            .unwrap_err();
        assert!(matches!(err, ToolError::InvalidArgs(_)));
    }

    #[tokio::test]
    async fn key_press_rejects_unknown() {
        let err = KeyPress
            .execute(serde_json::json!({ "key": "not-a-real-key-zz" }))
            .await
            .unwrap_err();
        assert!(matches!(err, ToolError::InvalidArgs(_)));
    }

    #[test]
    fn parse_button_names() {
        assert!(matches!(parse_button("left"), Ok(Button::Left)));
        assert!(matches!(parse_button("RIGHT"), Ok(Button::Right)));
        assert!(parse_button("side").is_err());
    }

    #[tokio::test]
    async fn wait_sleeps_briefly() {
        let out = Wait.execute(serde_json::json!({ "ms": 50 })).await.unwrap();
        assert!(out.contains("50"), "{out}");
    }
}
