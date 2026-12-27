use agent_client_protocol as acp;

pub fn status() -> String {

    let _ = std::any::type_name::<acp::AcpAgent>();
    let _ = std::any::type_name::<acp::Agent>();
    "acp — agent-client-protocol 2.2 linked  ·  TUI is the primary client  ·  IDE ACP host is next"
        .into()
}

pub fn print_cli_banner() {
    eprintln!("{}", status());
    eprintln!("Use the interactive TUI (default) or MCP stdio (`--mcp`) today.");
    eprintln!("Full ACP session hosting (stdio/JSON-RPC agent) lands as an IDE bridge.");
}
