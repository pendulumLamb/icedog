//! v0.1.0 registered "icedog". v0.1.1/2 could then import that same
//! registration under "icydog-icedog". A name is never enough to delete it.
use crate::adapters::{self, AdapterEnv};
use crate::error::Result;
use crate::mcp_config::{self, NativeMcp};
use crate::model::{AgentScope, PackageKind, PackageSource, State};
use crate::store;
use serde_json::{Value, json};
use std::path::Path;

pub(crate) const OLD: &str = "icedog";
pub(crate) const ADOPTED: &str = "icydog-icedog";

pub(crate) fn missing_command(entry: &Value) -> bool {
    let Some(command) = entry.get("command").and_then(Value::as_str) else {
        return false;
    };
    let path = Path::new(command);
    // Do not resolve PATH, shell substitutions or access network shares.
    path.is_absolute()
        && !command.starts_with(r"\\")
        && !command.starts_with("//")
        && !command.contains(['$', '%'])
        && (matches!(path.try_exists(), Ok(false)) || path.is_dir())
}

fn dead_self(entry: &Value) -> Option<Value> {
    let command = entry.get("command")?.as_str()?;
    let path = command.replace('\\', "/").to_ascii_lowercase();
    if !(path.ends_with("/icedog/icedog-desktop.exe")
        || path.ends_with("/icedog.app/contents/macos/icedog-desktop")
        || path.ends_with("/icedog/icedog-desktop"))
        || !missing_command(entry)
    {
        return None;
    }
    let expected = json!({"command": command, "args": ["mcp"]});
    (entry == &expected || entry == &json!({"command":command, "args":["mcp"], "type":"stdio"}))
        .then_some(expected)
}

fn remove_exact(target: &NativeMcp, adopted: Option<&Value>) -> Result<()> {
    for native in mcp_config::cleanup_targets(target) {
        remove_from_profile(&native, adopted)?;
    }
    Ok(())
}

fn remove_from_profile(target: &NativeMcp, adopted: Option<&Value>) -> Result<()> {
    let Some(old) = mcp_config::read_entries(target)? else {
        return Ok(());
    };
    let mut new = old.clone();
    for key in [OLD, ADOPTED] {
        let Some(entry) = old.get(key) else { continue };
        let parsed = mcp_config::parse_entry(target.style, entry);
        let Some(expected) = dead_self(&parsed) else {
            continue;
        };
        if key == ADOPTED && !adopted.is_some_and(|m| adapters::mcp_manifest_matches(m, &expected))
        {
            continue;
        }
        // The parser can drop client-only fields. Compare the native value
        // too, so an edited env, option or extra argument is never removed.
        if mcp_config::render_entry(target.style, key, &expected)? == *entry {
            new.remove(key);
        }
    }
    if new != old {
        mcp_config::write_entries(target, Some(&old), &new)?;
    }
    Ok(())
}

pub(crate) fn retire(env: &AdapterEnv, state: &mut State) -> Result<()> {
    let adopted = state
        .packages
        .get(OLD)
        .filter(|p| {
            let PackageSource::Local { path } = &p.source else {
                return false;
            };
            p.kind == PackageKind::Mcp
                && state.legacy_packages.contains(OLD)
                && adapters::supported_clients().iter().any(|client| {
                    adapters::global_mcp_config_path(env, client).is_ok_and(|native| {
                        Path::new(&store::path_string(&native)) == Path::new(path)
                    })
                })
        })
        .and_then(|_| store::mcp_manifest(&env.paths.store_dir().join(OLD)).ok())
        .and_then(|m| dead_self(&m));
    for client in adapters::supported_clients() {
        let target = adapters::global_mcp_target(env, client)?;
        if let Err(err) = remove_exact(&target, adopted.as_ref()) {
            // An unrelated malformed client must not prevent normal startup.
            // Keep provenance until all known legacy bindings can be cleaned.
            if adopted.is_some()
                && state.agents.values().any(|a| {
                    a.client == *client
                        && a.configs
                            .iter()
                            .any(|c| state.configs.get(c).is_some_and(|c| c.package == OLD))
                })
            {
                return Err(err);
            }
            tracing::warn!("legacy MCP scan skipped {client}: {err}");
        }
    }
    if adopted.is_none() {
        return Ok(());
    }
    for agent in state
        .agents
        .values()
        .filter(|a| a.scope == AgentScope::Project)
    {
        if agent
            .target
            .as_deref()
            .is_some_and(|p| Path::new(p).is_dir())
            && agent
                .configs
                .iter()
                .any(|c| state.configs.get(c).is_some_and(|c| c.package == OLD))
        {
            for target in adapters::target_paths(env, agent)? {
                remove_exact(&target.mcp, adopted.as_ref())?;
            }
        }
    }
    for agent in state.agents.values_mut() {
        agent
            .configs
            .retain(|name| !state.configs.get(name).is_some_and(|c| c.package == OLD));
    }
    state.configs.retain(|_, config| config.package != OLD);
    state.packages.remove(OLD);
    state.legacy_packages.remove(OLD);
    // Leave the old snapshot intact for recovery, outside the active graph.
    tracing::info!("retired imported legacy icedog MCP registration");
    Ok(())
}
