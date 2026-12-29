//! Query installed plugins only. The desktop protocol returns install policy
//! sources, including default apps. Authentication stays inside Codex.
use crate::plugins::AccountIssue;
use crate::process::background;
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{ChildStdin, ChildStdout, Command, Stdio};
use std::time::{Duration, Instant};

const LIMIT: u64 = 4 * 1024 * 1024;
const QUERY_TIMEOUT: Duration = Duration::from_secs(12);

pub(super) fn installed(root: &Path) -> Result<Value, AccountIssue> {
    let cli = find_cli().ok_or(AccountIssue::CliMissing)?;
    let command = || {
        let mut cmd = background(&cli);
        cmd.current_dir(root).env("CODEX_HOME", root);
        cmd
    };
    let mut server = command();
    server.args(["app-server", "--listen", "stdio://"]);
    let response = run(server, QUERY_TIMEOUT, |stdin, stdout| {
        installed_rpc(stdin, BufReader::new(stdout.take(LIMIT)))
    });
    match response {
        // Local-only results may also mean Codex is signed out. A scoped
        // legacy request distinguishes this case from zero installations.
        Ok(Some(inventory)) => return Ok(inventory),
        Ok(None) | Err(AccountIssue::CliUnsupported) => {}
        Err(issue) => return Err(issue),
    }
    let mut legacy = command();
    legacy.args(["plugin", "list", "--json", "--marketplace", super::REMOTE]);
    let bytes = output(legacy, QUERY_TIMEOUT)?;
    serde_json::from_slice(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes))
        .map_err(|_| AccountIssue::InvalidResponse)
}

fn read_reply(reader: &mut impl BufRead, id: u64) -> Result<Value, AccountIssue> {
    let mut line = String::new();
    loop {
        line.clear();
        if reader
            .read_line(&mut line)
            .map_err(|_| AccountIssue::InvalidResponse)?
            == 0
        {
            return Err(AccountIssue::InvalidResponse);
        }
        let mut response: Value =
            serde_json::from_str(&line).map_err(|_| AccountIssue::InvalidResponse)?;
        // Notifications and server-initiated requests are not responses.
        if response.get("method").is_some() || response["id"].as_u64() != Some(id) {
            continue;
        }
        if let Some(error) = response.get("error") {
            if error["code"] == -32601 {
                return Err(AccountIssue::CliUnsupported);
            }
            return Err(classify_failure(
                error["message"].as_str().unwrap_or("").as_bytes(),
            ));
        }
        return response
            .get_mut("result")
            .map(Value::take)
            .ok_or(AccountIssue::InvalidResponse);
    }
}

fn installed_rpc(
    mut stdin: impl Write,
    mut stdout: impl BufRead,
) -> Result<Option<Value>, AccountIssue> {
    let init = json!({
        "id": 1, "method": "initialize",
        "params": {
            "clientInfo": { "name": "icydog", "title": "icydog", "version": env!("CARGO_PKG_VERSION") },
            "capabilities": { "experimentalApi": true }
        }
    });
    writeln!(stdin, "{init}").map_err(|_| AccountIssue::Unavailable)?;
    read_reply(&mut stdout, 1)?;
    let ready = json!({"method":"initialized", "params":{}});
    let query = json!({"id":2, "method":"plugin/installed", "params":{"cwds":[]}});
    writeln!(stdin, "{ready}\n{query}").map_err(|_| AccountIssue::Unavailable)?;
    let mut result = read_reply(&mut stdout, 2)?;
    let markets = result
        .get_mut("marketplaces")
        .and_then(Value::as_array_mut)
        .ok_or(AccountIssue::InvalidResponse)?;
    let Some(market) = markets.iter_mut().find(|m| m["name"] == super::REMOTE) else {
        return Ok(None);
    };
    let mut rows = market["plugins"].take();
    for row in rows.as_array_mut().ok_or(AccountIssue::InvalidResponse)? {
        if !row.is_object() {
            return Err(AccountIssue::InvalidResponse);
        }
        row["pluginId"] = row["id"].take();
        row["marketplaceName"] = Value::from(super::REMOTE);
        if row["localVersion"].is_string() {
            row["version"] = row["localVersion"].take();
        }
    }
    let mut result = Value::Object(Default::default());
    result["installed"] = rows;
    Ok(Some(result))
}

fn find_cli() -> Option<PathBuf> {
    let program = if cfg!(windows) { "codex.exe" } else { "codex" };
    let path = std::env::var_os("PATH").unwrap_or_default();
    #[cfg(target_os = "macos")]
    for base in [
        PathBuf::from("/Applications"),
        dirs::home_dir()?.join("Applications"),
    ] {
        let bundled = base.join("Codex.app/Contents/Resources/codex");
        if bundled.is_file() {
            return Some(bundled);
        }
    }
    if let Some(cli) = std::env::split_paths(&path)
        .filter(|dir| dir.is_absolute())
        .map(|dir| dir.join(program))
        .find(|cli| cli.is_file())
    {
        return Some(cli);
    }
    #[cfg(windows)]
    {
        // Explorer-launched applications usually lack the Codex desktop
        // resources directory on PATH. Resolve the installed MSIX package.
        let windows = PathBuf::from(std::env::var_os("SystemRoot")?);
        let shell = windows.join(r"System32\WindowsPowerShell\v1.0\powershell.exe");
        let mut locate = background(shell);
        locate.current_dir(&windows).args([
            "-NoProfile", "-NoLogo", "-NonInteractive", "-Command",
            "[Console]::OutputEncoding = [Text.Encoding]::UTF8; (Get-AppxPackage -Name OpenAI.Codex | Select-Object -First 1).InstallLocation",
        ]);
        let bytes = output(locate, Duration::from_secs(5)).ok()?;
        let dir = PathBuf::from(
            std::str::from_utf8(&bytes)
                .ok()?
                .trim_start_matches('\u{feff}')
                .trim(),
        );
        let cli = dir.join(r"app\resources\codex.exe");
        (dir.is_absolute() && cli.is_file()).then_some(cli)
    }
    #[cfg(not(windows))]
    None
}

fn classify_failure(stderr: &[u8]) -> AccountIssue {
    let message = String::from_utf8_lossy(stderr).to_ascii_lowercase();
    let contains = |terms: &[&str]| terms.iter().any(|term| message.contains(term));
    if contains(&[
        "chatgpt authentication required",
        "not logged in",
        "login required",
        "401 unauthorized",
        "please log in",
        "please sign in",
    ]) {
        AccountIssue::LoginRequired
    } else if contains(&["remote plugins are not enabled", "plugins are disabled"]) {
        AccountIssue::Disabled
    } else if contains(&[
        "unrecognized subcommand",
        "unexpected argument",
        "unknown subcommand",
    ]) {
        AccountIssue::CliUnsupported
    } else if contains(&["timed out", "timeout"]) {
        AccountIssue::Timeout
    } else if contains(&[
        "error sending request",
        "error connecting",
        "dns error",
        "connection refused",
        "connection reset",
        "network is unreachable",
        "certificate error",
    ]) {
        AccountIssue::Network
    } else {
        AccountIssue::Unavailable
    }
}

fn output(command: Command, timeout: Duration) -> Result<Vec<u8>, AccountIssue> {
    run(command, timeout, |stdin, stdout| {
        drop(stdin);
        let mut bytes = Vec::new();
        stdout
            .take(LIMIT + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| AccountIssue::Unavailable)?;
        if bytes.len() > LIMIT as usize {
            return Err(AccountIssue::InvalidResponse);
        }
        Ok(bytes)
    })
}

// Drain both pipes concurrently. Close stdin after the reply and bound the
// shutdown of this one private stdio child, even if the server stops responding.
fn run<T: Send + 'static>(
    mut command: Command,
    timeout: Duration,
    exchange: impl FnOnce(ChildStdin, ChildStdout) -> Result<T, AccountIssue> + Send + 'static,
) -> Result<T, AccountIssue> {
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|_| AccountIssue::Unavailable)?;
    let stdin = child.stdin.take().expect("piped stdin");
    let stdout = child.stdout.take().expect("piped stdout");
    let stderr = child.stderr.take().expect("piped stderr");
    let (err_tx, err_rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut data = Vec::new();
        let _ = stderr.take(64 * 1024).read_to_end(&mut data);
        let _ = err_tx.send(classify_failure(&data));
    });
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(exchange(stdin, stdout));
    });
    let response = rx.recv_timeout(timeout);
    if let Ok(result) = response {
        let deadline = Instant::now() + Duration::from_millis(500);
        loop {
            match child.try_wait() {
                Ok(Some(status)) if !status.success() => {
                    let reason = err_rx
                        .recv_timeout(Duration::from_millis(100))
                        .unwrap_or(AccountIssue::Unavailable);
                    return Err(reason);
                }
                Ok(Some(_)) => return result,
                Ok(None) if Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(15))
                }
                _ => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return result;
                }
            }
        }
    }
    let _ = child.kill();
    let _ = child.wait();
    Err(AccountIssue::Timeout)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn desktop_protocol_asks_only_for_installed_plugins_and_skips_notifications() {
        let reply = json!({"id": 2, "result": {"marketplaces": [
            {"name": "openai-bundled", "plugins": [{"name": "system"}]},
            {"name": super::super::REMOTE, "plugins": [{
                "id": "music@openai-curated-remote", "installed": true, "enabled": false,
                "localVersion": "2.0", "version": "3.0", "installPolicy": "AVAILABLE"
            }]}
        ]}});
        let input = format!(
            "{{\"id\":1,\"result\":{{}}}}\n{{\"method\":\"config/warning\"}}\n{{\"id\":2,\"method\":\"prompt\"}}\n{reply}\n"
        );
        let mut sent = Vec::new();
        let listing = installed_rpc(&mut sent, input.as_bytes()).unwrap().unwrap();
        let rows = listing["installed"].as_array().unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["marketplaceName"], super::super::REMOTE);
        assert_eq!(rows[0]["pluginId"], "music@openai-curated-remote");
        assert_eq!(rows[0]["version"], "2.0");
        assert_eq!(rows[0]["enabled"], false);
        let messages: Vec<Value> = String::from_utf8(sent)
            .unwrap()
            .lines()
            .map(|s| serde_json::from_str(s).unwrap())
            .collect();
        assert_eq!(messages.len(), 3);
        assert_eq!(messages[0]["method"], "initialize");
        assert_eq!(messages[1]["method"], "initialized");
        assert_eq!(messages[2]["method"], "plugin/installed");
        assert_eq!(messages[2]["params"], json!({"cwds":[]}));
    }

    #[test]
    fn no_account_market_is_not_an_empty_installation() {
        let request = |reply: Value| {
            let input = format!("{{\"id\":1,\"result\":{{}}}}\n{reply}\n");
            installed_rpc(std::io::sink(), input.as_bytes())
        };
        assert_eq!(
            request(json!({"id":2,"result":{"marketplaces":[]}})),
            Ok(None)
        );
        let empty = json!({"id":2,"result":{"marketplaces":[
            {"name": super::super::REMOTE, "plugins":[]}
        ]}});
        assert_eq!(request(empty), Ok(Some(json!({"installed":[]}))));
        assert_eq!(
            request(json!({"id":2,"error":{"code":-32601}})),
            Err(AccountIssue::CliUnsupported)
        );
        for result in [
            json!([]),
            json!({}),
            json!({"marketplaces":[{"name":super::super::REMOTE, "plugins":[1]}]}),
        ] {
            assert_eq!(
                request(json!({"id":2,"result":result})),
                Err(AccountIssue::InvalidResponse)
            );
        }
    }

    #[test]
    fn cli_errors_are_classified_without_disclosing_the_diagnostics() {
        for (text, expected) in [
            (
                "Error: chatgpt authentication required for remote plugin catalog",
                AccountIssue::LoginRequired,
            ),
            (
                "Error: remote plugins are not enabled",
                AccountIssue::Disabled,
            ),
            (
                "error: unrecognized subcommand 'plugin'",
                AccountIssue::CliUnsupported,
            ),
            (
                "Caused by: error sending request for url",
                AccountIssue::Network,
            ),
            ("operation timed out", AccountIssue::Timeout),
            ("something else", AccountIssue::Unavailable),
        ] {
            let error = classify_failure(format!("{text}\nprivate configuration").as_bytes());
            assert_eq!(error, expected);
            assert!(!serde_json::to_string(&error).unwrap().contains("private"));
        }
    }
}
