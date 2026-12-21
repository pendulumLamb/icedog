// Prevents additional console window on Windows in release, DO NOT REMOVE!!
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    // `icedog-desktop mcp` runs the stdio MCP server, so agents can launch the
    // installed desktop executable directly without a separate CLI binary.
    if std::env::args().nth(1).as_deref() == Some("mcp") {
        let env = icedog_core::adapters::AdapterEnv::current();
        icedog_core::logging::init(&env.paths);
        if let Err(err) = icedog_core::mcp::serve(&env) {
            tracing::error!("mcp server failed: {err}");
            eprintln!("error: {err}");
            std::process::exit(1);
        }
        return;
    }
    icedog_desktop_lib::run()
}
