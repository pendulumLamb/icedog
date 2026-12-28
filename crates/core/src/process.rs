//! Child processes used by the desktop and MCP server must never take over
//! stdio or open a console. Capture their output for the calling operation.
use std::ffi::OsStr;
use std::process::{Command, Stdio};

pub(crate) fn background(program: impl AsRef<OsStr>) -> Command {
    let mut command = Command::new(program);
    command.stdin(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command
}

pub(crate) fn git() -> Command {
    let mut command = background("git");
    command
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GCM_INTERACTIVE", "never")
        .env("SSH_ASKPASS_REQUIRE", "never");
    command
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn helper_has_no_console() {
        const PROBE: &str = "ICYDOG_PROBE_CHILD_CONSOLE";
        if std::env::var_os(PROBE).is_some() {
            #[link(name = "kernel32")]
            unsafe extern "system" {
                fn GetConsoleWindow() -> *mut std::ffi::c_void;
            }
            // SAFETY: GetConsoleWindow takes no arguments or borrowed memory.
            assert!(unsafe { GetConsoleWindow() }.is_null());
            println!("no-console-confirmed");
            return;
        }
        let output = background(std::env::current_exe().unwrap())
            .env(PROBE, "1")
            .args([
                "--exact",
                "process::tests::helper_has_no_console",
                "--nocapture",
            ])
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        assert!(String::from_utf8_lossy(&output.stdout).contains("no-console-confirmed"));
    }
}
