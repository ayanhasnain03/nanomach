mod agent;
mod ai;
mod app;
mod config;
mod platform;
mod protocol;
mod session;
mod tools;
mod ui;
mod workspace;

use anyhow::Result;
use std::sync::Arc;
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> Result<()> {
    let _ = workspace::init();
    let mode = parse_mode(std::env::args().skip(1));

    match mode {
        RunMode::Mcp => {
            init_logging_stderr()?;
            tracing::info!("starting Natasha (mcp stdio)");
            let registry = Arc::new(tools::default_registry());
            protocol::mcp::serve_stdio(registry).await?;
        }
        RunMode::Acp => {
            init_logging_stderr()?;
            protocol::acp::print_cli_banner();
        }
        RunMode::Tui => {
            init_logging()?;
            tracing::info!(
                "starting Natasha (tui; {}; {}; mcp client+server)",
                workspace::status_line(),
                platform::platform_label(),
            );
            let mut app = app::App::new();
            app.run().await?;
        }
    }

    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RunMode {
    Tui,
    Mcp,
    Acp,
}

fn parse_mode(args: impl IntoIterator<Item = String>) -> RunMode {
    let mut mode = RunMode::Tui;
    for arg in args {
        match arg.as_str() {
            "--mcp" | "mcp" => mode = RunMode::Mcp,
            "--acp" | "acp" => mode = RunMode::Acp,
            "--help" | "-h" | "help" => {
                eprintln!(
                    "CALC - Natasha — AI computer agent\n  (default)  interactive TUI\n  --mcp      MCP stdio server\n  --acp      ACP status\n  --help     this message"
                );
                std::process::exit(0);
            }
            _ => {}
        }
    }
    mode
}

fn init_logging() -> Result<()> {
    let filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new("ai_computer_agent=warn,warn"));

    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(std::io::stderr)
        .with_target(false)
        .compact()
        .init();

    Ok(())
}

fn init_logging_stderr() -> Result<()> {
    init_logging()
}
