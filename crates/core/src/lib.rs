//! icedog core: state, store, routing, adapters and graph snapshot.

pub mod adapters;
pub mod classify;
pub mod error;
pub mod logging;
pub mod mcp;
pub mod mcp_config;
pub mod model;
pub mod ops;
pub mod plugins;
pub mod state;
pub mod store;

use std::ffi::OsStr;
use std::path::{Path, PathBuf};

pub const APP_NAME: &str = "icedog";

/// Resolve the icedog home directory.
///
/// Priority: non-empty `ICEDOG_HOME` override, then `~/.icedog-dev` for debug
/// builds and `~/.icedog` for release builds.
pub fn resolve_state_dir(home: &Path, is_debug: bool, override_dir: Option<&OsStr>) -> PathBuf {
    match override_dir.filter(|value| !value.is_empty()) {
        Some(dir) => PathBuf::from(dir),
        None => home.join(if is_debug { ".icedog-dev" } else { ".icedog" }),
    }
}

pub fn state_dir() -> PathBuf {
    let override_dir = std::env::var_os("ICEDOG_HOME");
    let home = dirs::home_dir().unwrap_or_else(|| PathBuf::from("."));
    resolve_state_dir(&home, cfg!(debug_assertions), override_dir.as_deref())
}

/// Debug builds must not touch real agent config directories unless the user
/// explicitly opts in with `ICEDOG_ALLOW_REAL_TARGETS=1`. Adapters prepend this
/// sandbox root to global client paths while a sandbox is active.
pub fn resolve_target_sandbox(
    state_dir: &Path,
    is_debug: bool,
    allow_real_targets: bool,
) -> Option<PathBuf> {
    (is_debug && !allow_real_targets).then(|| state_dir.join("targets"))
}

pub fn target_sandbox_dir() -> Option<PathBuf> {
    let allow_real = std::env::var("ICEDOG_ALLOW_REAL_TARGETS").is_ok_and(|value| value == "1");
    resolve_target_sandbox(&state_dir(), cfg!(debug_assertions), allow_real)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn override_takes_priority() {
        let home = Path::new("/home/user");
        let result = resolve_state_dir(home, true, Some(OsStr::new("/tmp/custom")));
        assert_eq!(result, PathBuf::from("/tmp/custom"));
    }

    #[test]
    fn empty_override_is_ignored() {
        let home = Path::new("/home/user");
        let result = resolve_state_dir(home, true, Some(OsStr::new("")));
        assert_eq!(result, home.join(".icedog-dev"));
    }

    #[test]
    fn debug_and_release_use_separate_dirs() {
        let home = Path::new("/home/user");
        assert_eq!(resolve_state_dir(home, true, None), home.join(".icedog-dev"));
        assert_eq!(resolve_state_dir(home, false, None), home.join(".icedog"));
    }

    #[test]
    fn debug_builds_sandbox_agent_targets_by_default() {
        let state = Path::new("/home/user/.icedog-dev");
        assert_eq!(
            resolve_target_sandbox(state, true, false),
            Some(state.join("targets"))
        );
    }

    #[test]
    fn release_or_explicit_opt_in_uses_real_targets() {
        let state = Path::new("/home/user/.icedog");
        assert_eq!(resolve_target_sandbox(state, false, false), None);
        assert_eq!(resolve_target_sandbox(state, true, true), None);
    }
}
