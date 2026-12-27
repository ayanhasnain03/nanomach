use enigo::Key;

use crate::tools::traits::ToolError;

#[derive(Debug, Clone)]
pub struct KeySequence {
    pub modifiers: Vec<Key>,
    pub key: Key,
}

pub fn parse_key(input: &str) -> Result<KeySequence, ToolError> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Err(ToolError::InvalidArgs("key must not be empty".into()));
    }
    if trimmed.contains('\0') {
        return Err(ToolError::InvalidArgs("key contains NUL".into()));
    }

    let parts: Vec<&str> = trimmed
        .split('+')
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .collect();
    if parts.is_empty() {
        return Err(ToolError::InvalidArgs("key must not be empty".into()));
    }
    if parts.len() > 4 {
        return Err(ToolError::InvalidArgs(
            "too many keys in chord (max 4)".into(),
        ));
    }

    let mut modifiers = Vec::new();
    for part in &parts[..parts.len() - 1] {
        modifiers.push(modifier_key(part)?);
    }
    let key = main_key(parts[parts.len() - 1])?;

    if parts.len() == 1 && is_modifier_name(parts[0]) {
        return Ok(KeySequence {
            modifiers: Vec::new(),
            key: modifier_key(parts[0])?,
        });
    }

    Ok(KeySequence { modifiers, key })
}

fn is_modifier_name(name: &str) -> bool {
    matches!(
        name.to_ascii_lowercase().as_str(),
        "ctrl"
            | "control"
            | "alt"
            | "option"
            | "shift"
            | "meta"
            | "cmd"
            | "command"
            | "win"
            | "super"
    )
}

fn modifier_key(name: &str) -> Result<Key, ToolError> {
    match name.to_ascii_lowercase().as_str() {
        "ctrl" | "control" => Ok(Key::Control),
        "alt" | "option" => Ok(Key::Alt),
        "shift" => Ok(Key::Shift),
        "meta" | "cmd" | "command" | "win" | "super" => Ok(Key::Meta),
        other => Err(ToolError::InvalidArgs(format!(
            "`{other}` is not a modifier (use ctrl|alt|shift|meta before the main key)"
        ))),
    }
}

fn main_key(name: &str) -> Result<Key, ToolError> {
    let lower = name.to_ascii_lowercase();
    match lower.as_str() {
        "enter" | "return" => Ok(Key::Return),
        "esc" | "escape" => Ok(Key::Escape),
        "tab" => Ok(Key::Tab),
        "space" | "spacebar" => Ok(Key::Space),
        "backspace" | "bksp" => Ok(Key::Backspace),
        "delete" | "del" => Ok(Key::Delete),
        "home" => Ok(Key::Home),
        "end" => Ok(Key::End),
        "pageup" | "pgup" => Ok(Key::PageUp),
        "pagedown" | "pgdn" => Ok(Key::PageDown),
        "up" | "arrowup" => Ok(Key::UpArrow),
        "down" | "arrowdown" => Ok(Key::DownArrow),
        "left" | "arrowleft" => Ok(Key::LeftArrow),
        "right" | "arrowright" => Ok(Key::RightArrow),
        "caps" | "capslock" => Ok(Key::CapsLock),
        "insert" | "ins" => Ok(Key::Insert),
        "printscreen" | "prtsc" => Ok(Key::PrintScr),

        "ctrl" | "control" => Ok(Key::Control),
        "alt" | "option" => Ok(Key::Alt),
        "shift" => Ok(Key::Shift),
        "meta" | "cmd" | "command" | "win" | "super" => Ok(Key::Meta),
        other => {
            if let Some(n) = other.strip_prefix('f') {
                if let Ok(num) = n.parse::<u8>() {
                    if (1..=12).contains(&num) {
                        return Ok(function_key(num));
                    }
                }
            }

            let mut chars = name.chars();
            if let (Some(c), None) = (chars.next(), chars.next()) {
                return Ok(Key::Unicode(c));
            }
            Err(ToolError::InvalidArgs(format!(
                "unknown key `{name}` (examples: enter, escape, tab, ctrl+c, f5, a)"
            )))
        }
    }
}

fn function_key(n: u8) -> Key {
    match n {
        1 => Key::F1,
        2 => Key::F2,
        3 => Key::F3,
        4 => Key::F4,
        5 => Key::F5,
        6 => Key::F6,
        7 => Key::F7,
        8 => Key::F8,
        9 => Key::F9,
        10 => Key::F10,
        11 => Key::F11,
        _ => Key::F12,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_simple_and_chord() {
        let enter = parse_key("enter").unwrap();
        assert!(enter.modifiers.is_empty());
        assert!(matches!(enter.key, Key::Return));

        let chord = parse_key("ctrl+c").unwrap();
        assert_eq!(chord.modifiers.len(), 1);
        assert!(matches!(chord.modifiers[0], Key::Control));
        assert!(matches!(chord.key, Key::Unicode('c')));
    }

    #[test]
    fn parses_function_key() {
        let f5 = parse_key("F5").unwrap();
        assert!(matches!(f5.key, Key::F5));
    }

    #[test]
    fn rejects_empty() {
        assert!(parse_key("").is_err());
        assert!(parse_key("   ").is_err());
    }
}
