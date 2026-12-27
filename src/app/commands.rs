#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    Help,
    Clear,
    Quit,
    Status,
    History,
    Tools,

    Mcp { args: Vec<String> },
    Acp,
    Workspace,
    Tasks,
    Save { id: Option<String> },
    Load { id: String },
    Sessions,
    Unknown { name: String },
}

impl Command {

    pub fn parse(line: &str) -> Option<Self> {
        let trimmed = line.trim();
        if !trimmed.starts_with('/') {
            return None;
        }

        let without_slash = &trimmed[1..];
        let mut parts = without_slash.split_whitespace();
        let name = parts.next().unwrap_or("").to_ascii_lowercase();
        let rest: Vec<String> = parts.map(|s| s.to_string()).collect();
        let arg = rest.first().cloned();

        match name.as_str() {
            "" | "help" | "?" => Some(Self::Help),
            "clear" | "cls" => Some(Self::Clear),
            "quit" | "exit" | "q" => Some(Self::Quit),
            "status" => Some(Self::Status),
            "history" => Some(Self::History),
            "tools" => Some(Self::Tools),
            "mcp" => Some(Self::Mcp { args: rest }),
            "acp" => Some(Self::Acp),
            "workspace" | "ws" => Some(Self::Workspace),
            "tasks" => Some(Self::Tasks),
            "sessions" => Some(Self::Sessions),
            "save" => Some(Self::Save { id: arg }),
            "load" => match arg {
                Some(id) => Some(Self::Load { id }),
                None => Some(Self::Unknown {
                    name: "load (need id)".into(),
                }),
            },
            other => Some(Self::Unknown {
                name: other.to_string(),
            }),
        }
    }

    pub fn help_text() -> &'static [&'static str] {
        &[
            "commands",
            "  /help            show this overlay",
            "  /clear           clear the chat transcript",
            "  /status          Natasha + model status",
            "  /workspace       show workspace root",
            "  /history         list recent prompts",
            "  /tools           list registered agent tools",
            "  /tasks           concurrent task board",
            "  /save [id]       save chat session",
            "  /load <id>       load chat session",
            "  /sessions        list saved sessions",
            "  /mcp             MCP client status + connect options",
            "  /mcp help        MCP subcommands (connect, add github, …)",
            "  /acp             ACP protocol status",
            "  /quit            exit Natasha",
            "",
            "keys",
            "  Enter            send message / run command",
            "  Shift+Enter      new line in the prompt (Alt+Enter / Ctrl+J)",
            "  Esc / Ctrl+C     cancel Natasha while busy",
            "  y / n            allow / deny Ask tools",
            "  ↑ / ↓            move in textarea · history at edges",
            "  PgUp / PgDn      scroll chat",
            "  F1 / ?           help",
            "  Ctrl+L           clear chat",
            "  Ctrl+Q           quit",
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_known_commands() {
        assert_eq!(Command::parse("/help"), Some(Command::Help));
        assert_eq!(Command::parse("/CLEAR"), Some(Command::Clear));
        assert_eq!(Command::parse("  /quit  "), Some(Command::Quit));
        assert_eq!(Command::parse("/status"), Some(Command::Status));
        assert_eq!(
            Command::parse("/mcp"),
            Some(Command::Mcp { args: vec![] })
        );
        assert_eq!(
            Command::parse("/mcp connect github"),
            Some(Command::Mcp {
                args: vec!["connect".into(), "github".into()]
            })
        );
        assert_eq!(Command::parse("/acp"), Some(Command::Acp));
        assert_eq!(Command::parse("/workspace"), Some(Command::Workspace));
        assert_eq!(Command::parse("/tasks"), Some(Command::Tasks));
        assert_eq!(
            Command::parse("/save demo"),
            Some(Command::Save {
                id: Some("demo".into())
            })
        );
        assert_eq!(
            Command::parse("/load demo"),
            Some(Command::Load { id: "demo".into() })
        );
    }

    #[test]
    fn non_commands_are_none() {
        assert_eq!(Command::parse("hello"), None);
        assert_eq!(Command::parse(""), None);
    }

    #[test]
    fn unknown_command() {
        assert_eq!(
            Command::parse("/foo"),
            Some(Command::Unknown { name: "foo".into() })
        );
    }
}
