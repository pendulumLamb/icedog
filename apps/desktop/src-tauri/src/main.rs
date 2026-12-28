// Prevents additional console window on Windows in release, DO NOT REMOVE!!
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    // Run before Tauri setup, logging reset and MCP maintenance.
    // NSIS waits for this process and aborts uninstall on any non-zero exit.
    let mut args = std::env::args_os().skip(1);
    let command = args.next();
    if command.as_deref() == Some(std::ffi::OsStr::new("--prepare-uninstall")) {
        if args.next().is_some() {
            std::process::exit(2);
        }
        let env = icydog_core::adapters::AdapterEnv::current();
        if let Err(err) = icydog_core::ops::prepare_uninstall(&env) {
            icydog_core::logging::init(&env.paths);
            tracing::error!("uninstall cleanup failed: {err}");
            eprintln!("uninstall cleanup failed: {err}");
            std::process::exit(1);
        }
        return;
    }

    // `icydog-desktop mcp` runs the stdio MCP server, so agents can launch the
    // installed desktop executable directly without a separate CLI binary.
    if command.as_deref() == Some(std::ffi::OsStr::new("mcp")) {
        let env = icydog_core::adapters::AdapterEnv::current();
        icydog_core::logging::init(&env.paths);
        let client = match (args.next(), args.next(), args.next()) {
            (None, None, None) => None,
            (Some(flag), Some(client), None) if flag == "--agent" => client.into_string().ok(),
            _ => std::process::exit(2),
        };
        if let Err(err) = icydog_core::mcp::serve_for_agent(&env, client.as_deref()) {
            tracing::error!("mcp server failed: {err}");
            eprintln!("error: {err}");
            std::process::exit(1);
        }
        return;
    }
    icydog_desktop_lib::run()
}
