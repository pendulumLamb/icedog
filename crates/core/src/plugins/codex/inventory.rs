//! Ask Codex for its installed remote plugins. The CLI owns authentication;
//! icydog never reads login files, cookies or remote installation identifiers.
use crate::process::background;
use serde_json::Value;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

pub(super) fn installed(root: &Path) -> Option<Value> {
    let cli = find_cli()?;
    let mut command = background(cli);
    command
        .current_dir(root)
        .env("CODEX_HOME", root)
        // A qualified request reports login and network errors instead of
        // quietly returning an empty local inventory.
        .args(["plugin", "list", "--json", "--marketplace", super::REMOTE]);
    let bytes = output(command, Duration::from_secs(12))?;
    serde_json::from_slice(&bytes).ok()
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
        let bytes = output(locate, Duration::from_secs(5))?;
        let dir = PathBuf::from(
            std::str::from_utf8(&bytes)
                .ok()?
                .trim_start_matches('\u{feff}')
                .trim(),
        );
        let cli = dir.join(r"app\resources\codex.exe");
        return (dir.is_absolute() && cli.is_file()).then_some(cli);
    }
    #[cfg(not(windows))]
    None
}

// Drain stdout concurrently so a large list cannot fill the pipe. Bound both
// the amount read and elapsed time, and never forward CLI diagnostics.
fn output(mut command: Command, timeout: Duration) -> Option<Vec<u8>> {
    const LIMIT: u64 = 4 * 1024 * 1024;
    let mut child = command
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let stdout = child.stdout.take()?;
    let (tx, rx) = std::sync::mpsc::channel();
    let deadline = Instant::now() + timeout;
    std::thread::spawn(move || {
        let mut bytes = Vec::new();
        if stdout.take(LIMIT + 1).read_to_end(&mut bytes).is_ok() && bytes.len() <= LIMIT as usize {
            let _ = tx.send(bytes);
        }
    });
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                if !status.success() {
                    return None;
                }
                return rx
                    .recv_timeout(deadline.saturating_duration_since(Instant::now()))
                    .ok();
            }
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(35)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
}
