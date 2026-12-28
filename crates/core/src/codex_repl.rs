//! Codex Desktop supplies its own node_repl command and runtime environment.
//! A refresh must not rename that registration or redistribute its session data.
use crate::adapters::{self, AdapterEnv, CLIENT_CODEX};
use crate::error::{CoreError, Result};
use crate::model::{AgentScope, PackageKind, PackageSource, State};
use crate::{mcp_config, state, store};
use serde_json::Value;
use std::path::Path;

const NAME: &str = "node_repl";
const AGENT: &str = "codex:global";

pub(crate) fn bundled(client: &str, key: &str, entry: &Value) -> bool {
    if client != CLIENT_CODEX || key != NAME {
        return false;
    }
    let Some(command) = entry.get("command").and_then(Value::as_str) else {
        return false;
    };
    let path = command.replace('\\', "/").to_ascii_lowercase();
    let stem = path.strip_suffix(".exe").unwrap_or(&path);
    stem.ends_with("/resources/cua_node/bin/node_repl")
        && (stem.contains("/openai.codex_")
            || stem.contains("/codex.app/contents/")
            || entry
                .get("env")
                .and_then(|v| v.get("NODE_REPL_NODE_PATH"))
                .is_some())
}

// Only undo the specific automatic takeover made by earlier versions.
// Leave manual imports, disabled configurations and shared packages alone.
pub(crate) fn release_on_refresh(env: &AdapterEnv, state: &mut State) -> Result<()> {
    let Some(saved) = state
        .adopted_mcps
        .get(CLIENT_CODEX)
        .and_then(|m| m.get(NAME))
    else {
        return Ok(());
    };
    let original: Value = serde_json::from_str(saved)?;
    if !bundled(CLIENT_CODEX, NAME, &original)
        || !state
            .configs
            .get(NAME)
            .is_some_and(|c| c.enabled && c.package == NAME)
        || state
            .configs
            .iter()
            .any(|(k, c)| k != NAME && c.package == NAME)
    {
        return Ok(());
    }
    let Some(agent) = state.agents.get(AGENT) else {
        return Ok(());
    };
    let bound = |a: &crate::model::Agent| a.configs.iter().any(|c| c == NAME);
    if agent.scope != AgentScope::Global
        || agent.client != CLIENT_CODEX
        || !bound(agent)
        || state.agents.iter().any(|(id, a)| id != AGENT && bound(a))
        || state
            .adopted_mcps
            .iter()
            .any(|(client, map)| client != CLIENT_CODEX && map.contains_key(NAME))
    {
        return Ok(());
    }

    let target = adapters::global_mcp_target(env, CLIENT_CODEX)?;
    let Some(package) = state.packages.get(NAME) else {
        return Ok(());
    };
    let PackageSource::Local { path } = &package.source else {
        return Ok(());
    };
    let dir = env.paths.store_dir().join(NAME);
    if package.kind != PackageKind::Mcp
        || Path::new(path) != Path::new(&store::path_string(&target.path))
        || store::digest_dir(&dir)? != package.digest
        || store::mcp_manifest(&dir)? != mcp_config::parse_entry(target.style, &original)
    {
        return Ok(());
    }
    let Some(old) = mcp_config::read_entries(&target)? else {
        return Err(CoreError::msg("Codex node_repl registration missing"));
    };
    let key = adapters::mcp_key_for(NAME);
    let expected = mcp_config::render_entry(
        target.style,
        &key,
        &mcp_config::parse_entry(target.style, &original),
    )?;
    // Codex may have refreshed its own entry since the takeover. Keep the
    // current built-in command (and its environment), never overwrite it.
    if old
        .get(NAME)
        .is_some_and(|raw| !bundled(CLIENT_CODEX, NAME, raw))
        || old.get(&key).is_some_and(|raw| raw != &expected)
        || (!old.contains_key(NAME) && !old.contains_key(&key))
    {
        return Err(CoreError::msg("Codex node_repl registration changed"));
    }
    let mut next = old.clone();
    next.remove(&key);
    next.entry(NAME).or_insert(original);
    if next != old {
        if mcp_config::read_entries(&target)?.as_ref() != Some(&old) {
            return Err(CoreError::msg("Codex node_repl registration changed"));
        }
        mcp_config::write_entries(&target, Some(&old), &next)?;
    }
    // Persist after the native write. If interrupted, a retry recognizes the
    // restored entry. Keep the old snapshot out of the active package list.
    if let Some(agent) = state.agents.get_mut(AGENT) {
        agent.configs.retain(|name| name != NAME);
    }
    state.configs.remove(NAME);
    state.packages.remove(NAME);
    state.legacy_packages.remove(NAME);
    if let Some(originals) = state.adopted_mcps.get_mut(CLIENT_CODEX) {
        originals.remove(NAME);
        if originals.is_empty() {
            state.adopted_mcps.remove(CLIENT_CODEX);
        }
    }
    state::save_state_to(&env.paths, state)?;
    tracing::info!("returned built-in node_repl registration to Codex");
    Ok(())
}
