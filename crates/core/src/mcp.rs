use crate::adapters::AdapterEnv;
use crate::error::CoreError;
use crate::ops;
use serde::Serialize;
use serde_json::{json, Value};
use std::error::Error;
use std::io::{BufRead, Write};

pub fn serve(env: &AdapterEnv) -> Result<(), Box<dyn Error>> {
    serve_for_agent(env, None)
}

pub fn serve_for_agent(env: &AdapterEnv, client: Option<&str>) -> Result<(), Box<dyn Error>> {
    serve_io(env, client, std::io::stdin().lock(), std::io::stdout().lock())
}

/// 处理换行分隔的 JSON-RPC 2.0 消息（MCP stdio 传输）。
/// 无 `id` 的通知不回复；工具调用失败包装成 `isError` 结果而不是协议错误，便于 Agent 读到原因。
pub fn serve_io<R: BufRead, W: Write>(
    env: &AdapterEnv,
    client: Option<&str>,
    mut reader: R,
    mut writer: W,
) -> Result<(), Box<dyn Error>> {
    let mut line = String::new();
    loop {
        line.clear();
        if reader.read_line(&mut line)? == 0 {
            break;
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let response = match serde_json::from_str::<Value>(trimmed) {
            Ok(request) => handle_request(env, client, &request),
            Err(err) => Some(error_response(
                Value::Null,
                -32700,
                &format!("parse error: {err}"),
            )),
        };
        if let Some(response) = response {
            writeln!(writer, "{response}")?;
            writer.flush()?;
            // Record discovery without logging tool inputs, client data or responses.
            if let Some(tools) = response.pointer("/result/tools").and_then(Value::as_array) {
                tracing::info!("MCP tools/list: returned {} tools", tools.len());
            }
        }
    }
    Ok(())
}

fn error_response(id: Value, code: i64, message: &str) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": { "code": code, "message": message }
    })
}

fn handle_request(env: &AdapterEnv, client: Option<&str>, request: &Value) -> Option<Value> {
    // Notifications (no id) never get a response.
    let id = request.get("id")?.clone();
    let method = request
        .get("method")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let params = request.get("params").cloned().unwrap_or(Value::Null);
    let result: Result<Value, (i64, String)> = match method {
        "initialize" => {
            let version = params
                .get("protocolVersion")
                .and_then(Value::as_str)
                .unwrap_or("2024-11-05");
            Ok(json!({
                "protocolVersion": version,
                "capabilities": { "tools": {} },
                "serverInfo": { "name": "icydog", "version": env!("CARGO_PKG_VERSION") }
            }))
        }
        "ping" => Ok(json!({})),
        "tools/list" => Ok(json!({ "tools": tool_definitions() })),
        "tools/call" => {
            let name = params
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let arguments = params
                .get("arguments")
                .cloned()
                .unwrap_or_else(|| json!({}));
            match call_tool(env, client, name, &arguments) {
                Ok(text) => Ok(json!({
                    "content": [{ "type": "text", "text": text }],
                    "isError": false
                })),
                Err(err) => Ok(json!({
                    "content": [{ "type": "text", "text": err.to_string() }],
                    "isError": true
                })),
            }
        }
        _ => Err((-32601, format!("method not found: {method}"))),
    };
    Some(match result {
        Ok(result) => json!({ "jsonrpc": "2.0", "id": id, "result": result }),
        Err((code, message)) => error_response(id, code, &message),
    })
}

fn required_str<'a>(args: &'a Value, key: &str) -> Result<&'a str, CoreError> {
    args.get(key)
        .and_then(Value::as_str)
        .filter(|value| !value.trim().is_empty())
        .ok_or_else(|| CoreError::msg(format!("missing required argument: {key}")))
}

fn required_bool(args: &Value, key: &str) -> Result<bool, CoreError> {
    args.get(key)
        .and_then(Value::as_bool)
        .ok_or_else(|| CoreError::msg(format!("missing required argument: {key}")))
}

fn pretty<T: Serialize>(value: &T) -> Result<String, CoreError> {
    Ok(serde_json::to_string_pretty(value)?)
}

fn call_tool(env: &AdapterEnv, client: Option<&str>, name: &str, args: &Value) -> Result<String, CoreError> {
    match name {
        "get_status" => pretty(&ops::get_graph(env)?),
        "refresh" => {
            let client = client.ok_or_else(|| CoreError::msg(
                "Bind icydog MCP to a global Agent in the desktop app, then restart that Agent."
            ))?;
            pretty(&ops::refresh_from_mcp(env, client)?)
        }
        "import_package" => {
            let source = required_str(args, "source")?;
            let package_name = args
                .get("name")
                .and_then(Value::as_str)
                .map(str::to_string);
            let subpath = args
                .get("path")
                .and_then(Value::as_str)
                .map(str::to_string);
            pretty(&ops::import_package(env, source, package_name, subpath)?)
        }
        "create_config" => {
            let config_name = required_str(args, "name")?;
            let package = required_str(args, "package")?;
            pretty(&ops::create_config(env, config_name, package)?)
        }
        "set_config_enabled" => {
            let config_name = required_str(args, "name")?;
            let enabled = required_bool(args, "enabled")?;
            pretty(&ops::set_config_enabled(env, config_name, enabled)?)
        }
        "bind_config" => {
            let agent_id = required_str(args, "agent_id")?;
            let config_name = required_str(args, "config")?;
            pretty(&ops::bind_agent_config(env, agent_id, config_name)?)
        }
        "unbind_config" => {
            let agent_id = required_str(args, "agent_id")?;
            let config_name = required_str(args, "config")?;
            pretty(&ops::unbind_agent_config(env, agent_id, config_name)?)
        }
        "connect_config_to_project" => {
            let config_name = required_str(args, "config")?;
            let project = required_str(args, "project")?;
            pretty(&ops::connect_config_to_project(env, config_name, project)?)
        }
        "delete_config" => pretty(&ops::delete_config(env, required_str(args, "name")?)?),
        "delete_package" => pretty(&ops::delete_package(env, required_str(args, "package")?)?),
        "apply" => pretty(&ops::apply_all(env)?),
        "doctor" => {
            let fix = args.get("fix").and_then(Value::as_bool).unwrap_or(false);
            pretty(&ops::doctor(env, fix)?)
        }
        _ => Err(CoreError::msg(format!("unknown tool: {name}"))),
    }
}

fn tool_definitions() -> Value {
    json!([
        {
            "name": "get_status",
            "description": "Show the current icydog graph: packages, configs, agents, statuses and diagnostics.",
            "inputSchema": { "type": "object", "properties": {} }
        },
        {
            "name": "refresh",
            "description": "Only on user request from a bound global Agent. Scan all detected global clients, adopt eligible skills and MCP entries, restore ignored global agents and apply. Includes Codex user .agents/skills and .codex/skills.",
            "inputSchema": { "type": "object", "properties": {} }
        },
        {
            "name": "import_package",
            "description": "Import a skill or MCP package from a local directory, git/GitHub repository, or a startup command (e.g. `npx -y tavily-mcp`).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "source": { "type": "string", "description": "Local path, git/GitHub URL, or startup command." },
                    "name": { "type": "string", "description": "Optional package name override." },
                    "path": { "type": "string", "description": "Optional subpath inside the repository." }
                },
                "required": ["source"]
            }
        },
        {
            "name": "create_config",
            "description": "Create an atomic config for a skill package; an MCP package already has its single config named after the package.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "name": { "type": "string", "description": "Config name." },
                    "package": { "type": "string", "description": "Package name." }
                },
                "required": ["name", "package"]
            }
        },
        {
            "name": "set_config_enabled",
            "description": "Enable or disable a config. Disabled configs keep their bindings but write nothing.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "name": { "type": "string", "description": "Config name." },
                    "enabled": { "type": "boolean" }
                },
                "required": ["name", "enabled"]
            }
        },
        {
            "name": "bind_config",
            "description": "Bind a config to an agent. Agent ids look like `claude-code:global`, `kimi-code:global`, or `*:project:<path>`.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "agent_id": { "type": "string" },
                    "config": { "type": "string" }
                },
                "required": ["agent_id", "config"]
            }
        },
        {
            "name": "unbind_config",
            "description": "Remove a config binding from an agent and clean up its managed artifacts.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "agent_id": { "type": "string" },
                    "config": { "type": "string" }
                },
                "required": ["agent_id", "config"]
            }
        },
        {
            "name": "connect_config_to_project",
            "description": "Connect a config to a project directory: creates or reuses the project agent (applies to every supported client) and binds the config.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "config": { "type": "string" },
                    "project": { "type": "string", "description": "Project directory path." }
                },
                "required": ["config", "project"]
            }
        },
        {
            "name": "delete_config",
            "description": "Delete a config. Fails while it is still bound to any agent; unbind it first so its managed artifacts are cleaned up.",
            "inputSchema": {
                "type": "object",
                "properties": { "name": { "type": "string" } },
                "required": ["name"]
            }
        },
        {
            "name": "delete_package",
            "description": "Delete a package from the store. Fails while any config still uses it.",
            "inputSchema": {
                "type": "object",
                "properties": { "package": { "type": "string" } },
                "required": ["package"]
            }
        },
        {
            "name": "apply",
            "description": "Apply the current state to all agent configs and report changes and errors.",
            "inputSchema": { "type": "object", "properties": {} }
        },
        {
            "name": "doctor",
            "description": "Check drift and conflicts; with fix=true, repair drifted or missing managed artifacts.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "fix": { "type": "boolean", "description": "Repair problems (default false)." }
                }
            }
        }
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn handles_initialize_list_and_calls() {
        let tmp = tempfile::tempdir().unwrap();
        let env = AdapterEnv::for_test(tmp.path());
        let input = [
            r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"test","version":"1"}}}"#,
            r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
            r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#,
            r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"get_status","arguments":{}}}"#,
            r#"{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"create_config","arguments":{"name":"x","package":"missing"}}}"#,
            r#"{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"refresh","arguments":{}}}"#,
            r#"{"jsonrpc":"2.0","id":6,"method":"nope"}"#,
        ]
        .join("\n")
            + "\n";
        let mut out = Vec::new();
        serve_io(&env, None, input.as_bytes(), &mut out).unwrap();
        let lines: Vec<Value> = String::from_utf8(out)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        assert_eq!(lines.len(), 6);
        assert_eq!(lines[0]["result"]["protocolVersion"], "2025-06-18");
        assert_eq!(lines[0]["result"]["serverInfo"]["name"], "icydog");
        let tools = lines[1]["result"]["tools"].as_array().unwrap();
        assert!(tools.iter().any(|tool| tool["name"] == "refresh"));
        assert_eq!(lines[2]["result"]["isError"], false);
        assert_eq!(lines[3]["result"]["isError"], true);
        assert_eq!(lines[4]["result"]["isError"], true);
        assert_eq!(lines[5]["error"]["code"], -32601);
    }
}
