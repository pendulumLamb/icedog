//! icydog core: state, store, routing, adapters and graph snapshot.

pub mod adapters;
mod artifacts;
pub mod classify;
mod codex_repl;
pub mod error;
mod legacy;
pub mod logging;
pub mod mcp;
pub mod mcp_config;
pub mod model;
pub mod ops;
pub mod plugins;
mod process;
pub mod state;
pub mod store;
mod uninstall;

use std::ffi::OsStr;
use std::path::{Path, PathBuf};

pub const APP_NAME: &str = "icydog";

#[derive(Debug, serde::Serialize)]
pub struct StateDirInfo {
    pub path: PathBuf,
    pub debug: bool,
    pub overridden: bool,
}

/// Resolve the icydog home directory.
///
/// Priority: non-empty `ICYDOG_HOME` override, then `~/.icydog-dev` for debug
/// builds and `~/.icydog` for release builds.
pub fn resolve_state_dir(home: &Path, is_debug: bool, override_dir: Option<&OsStr>) -> PathBuf {
    resolve_state_info(home, is_debug, override_dir).path
}

fn resolve_state_info(home: &Path, debug: bool, override_dir: Option<&OsStr>) -> StateDirInfo {
    let custom = override_dir.filter(|value| !value.is_empty());
    StateDirInfo {
        path: custom
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join(if debug { ".icydog-dev" } else { ".icydog" })),
        debug,
        overridden: custom.is_some(),
    }
}

pub fn state_info() -> StateDirInfo {
    let override_dir = std::env::var_os("ICYDOG_HOME");
    let home = dirs::home_dir().unwrap_or_else(|| PathBuf::from("."));
    resolve_state_info(&home, cfg!(debug_assertions), override_dir.as_deref())
}

pub fn state_dir() -> PathBuf {
    state_info().path
}

/// debug 构建默认把全局 Agent 目标沙箱到 `<state_dir>/targets`，只有显式设置
/// `ICYDOG_ALLOW_REAL_TARGETS=1` 才碰真实配置；release 构建直接使用真实目录。
/// 所有适配器路径解析都必须经过 `AdapterEnv`，不能自行拼接 home。
pub fn resolve_target_sandbox(
    state_dir: &Path,
    is_debug: bool,
    allow_real_targets: bool,
) -> Option<PathBuf> {
    (is_debug && !allow_real_targets).then(|| state_dir.join("targets"))
}

pub fn target_sandbox_dir() -> Option<PathBuf> {
    let allow_real = std::env::var("ICYDOG_ALLOW_REAL_TARGETS").is_ok_and(|value| value == "1");
    resolve_target_sandbox(&state_dir(), cfg!(debug_assertions), allow_real)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn state_info_reports_the_actual_build_even_with_a_custom_directory() {
        let home = Path::new("/home/user");
        let custom = resolve_state_info(home, false, Some(OsStr::new("/tmp/.icydog-dev")));
        assert!(custom.overridden && !custom.debug);
        assert_eq!(custom.path, Path::new("/tmp/.icydog-dev"));
        let dev = resolve_state_info(home, true, Some(OsStr::new("")));
        assert!(dev.debug && !dev.overridden);
        assert_eq!(dev.path, home.join(".icydog-dev"));
        let release = resolve_state_info(home, false, None);
        assert!(!release.debug && !release.overridden);
        assert_eq!(release.path, home.join(".icydog"));
    }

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
        assert_eq!(result, home.join(".icydog-dev"));
    }

    #[test]
    fn debug_and_release_use_separate_dirs() {
        let home = Path::new("/home/user");
        assert_eq!(resolve_state_dir(home, true, None), home.join(".icydog-dev"));
        assert_eq!(resolve_state_dir(home, false, None), home.join(".icydog"));
    }

    #[test]
    fn debug_builds_sandbox_agent_targets_by_default() {
        let state = Path::new("/home/user/.icydog-dev");
        assert_eq!(
            resolve_target_sandbox(state, true, false),
            Some(state.join("targets"))
        );
    }

    #[test]
    fn release_or_explicit_opt_in_uses_real_targets() {
        let state = Path::new("/home/user/.icydog");
        assert_eq!(resolve_target_sandbox(state, false, false), None);
        assert_eq!(resolve_target_sandbox(state, true, true), None);
    }
}
