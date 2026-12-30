use crate::adapters::{self, AdapterEnv, PreviousMcp};
use crate::classify;
use crate::{artifacts, legacy, mcp_config, uninstall};
use crate::error::{CoreError, Result};
use crate::model::*;
use crate::plugins;
use crate::state::{self, IcydogPaths};
use crate::store;
use serde::Serialize;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ApplyReport {
    pub changed: Vec<String>,
    pub errors: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DoctorReport {
    pub diagnostics: Vec<Diagnostic>,
    pub changed: Vec<String>,
    pub errors: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RestoreReport {
    pub snapshot: GraphSnapshot,
    pub changed: Vec<String>,
    pub errors: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportOutcome {
    pub snapshot: GraphSnapshot,
    pub already_imported_into: Option<String>,
    pub created_config: Option<String>,
    pub updated: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateOutcome {
    pub snapshot: GraphSnapshot,
    pub updated: bool,
}

/// 把当前机器上探测到的全局 Agent 同步进 state：
/// - 移除已下线客户端（含旧版项目级 Agent）的节点，避免永久 apply 报错；
/// - 只绑定了自动内容（空或 icydog 自身 MCP）且已探测不到的全局 Agent 会被清理；
/// - 新探测到的客户端自动加入（除非用户曾删除并记入 ignored_agents）。
fn ensure_detected_agents(env: &AdapterEnv, state: &mut State) {
    let removed: Vec<String> = state
        .agents
        .iter()
        .filter(|(_, agent)| {
            agent.client != adapters::CLIENT_ALL
                && !adapters::is_supported_client(&agent.client)
        })
        .map(|(id, _)| id.clone())
        .collect();
    for id in removed {
        state.agents.remove(&id);
        tracing::info!("removed agent for unsupported client {id}");
    }
    let detected = adapters::detect_global_clients(env);
    // Drop global agents that are no longer detected and only hold bindings
    // created automatically (none or icydog's own MCP), e.g. after a client
    // directory turned out to be a skills-only stub.
    let stale: Vec<String> = state
        .agents
        .iter()
        .filter(|(_, agent)| {
            agent.scope == AgentScope::Global
                && !detected.contains(&agent.client.as_str())
                && agent.configs.iter().all(|config_name| {
                    state.configs.get(config_name).is_none_or(|config| {
                        config.package == adapters::SELF_MCP_PACKAGE
                    })
                })
        })
        .map(|(id, _)| id.clone())
        .collect();
    for id in stale {
        state.agents.remove(&id);
        tracing::info!("removed undetected global agent {id}");
    }
    for client in detected {
        let id = format!("{client}:global");
        if state.ignored_agents.contains(&id) {
            continue;
        }
        state.agents.entry(id).or_insert_with(|| Agent {
            client: client.to_string(),
            scope: AgentScope::Global,
            target: None,
            configs: Vec::new(),
        });
    }
}

fn load_detected(env: &AdapterEnv) -> Result<State> {
    let mut state = state::load_state_from(&env.paths)?;
    ensure_detected_agents(env, &mut state);
    Ok(state)
}

fn apply_to_report(
    env: &AdapterEnv,
    state: &State,
    id: &str,
    agent: &Agent,
    previous: Option<&PreviousMcp>,
    report: &mut ApplyReport,
) {
    match adapters::apply_agent_with_previous_mcp(env, state, agent, previous) {
        Ok(result) => {
            report.changed.extend(
                result
                    .changed
                    .into_iter()
                    .map(|item| format!("{id}: {item}")),
            );
            report
                .errors
                .extend(result.errors.into_iter().map(|err| format!("{id}: {err}")));
        }
        Err(err) => report.errors.push(format!("{id}: {err}")),
    }
}

fn apply_state(
    env: &AdapterEnv,
    state: &mut State,
    previous: Option<&PreviousMcp>,
    include: impl Fn(&Agent) -> bool,
) -> Result<ApplyReport> {
    let selected = state.agents.iter().filter(|(_, agent)| include(agent));
    let missing = artifacts::absent(env, selected.clone().map(|(_, agent)| agent));
    let mut report = ApplyReport {
        changed: Vec::new(),
        errors: Vec::new(),
    };
    for (id, agent) in selected {
        apply_to_report(env, state, id, agent, previous, &mut report);
    }
    if !report.changed.is_empty() || !report.errors.is_empty() {
        tracing::info!(
            "apply: {} changed, {} errors",
            report.changed.len(),
            report.errors.len()
        );
    }
    for error in &report.errors {
        tracing::warn!("apply error: {error}");
    }
    artifacts::remember(env, state, missing)?;
    Ok(report)
}

/// 保存 state 后按需 apply：调用方必须持有 state 锁，保证“保存 + 写入 Agent 产物”原子串行。
/// apply 的单项错误记录在 `state.apply_errors` 里随快照返回，不阻止其他 Agent 继续应用。
fn save_and_apply(env: &AdapterEnv, state: &mut State, auto_apply: bool) -> Result<()> {
    save_and_apply_with_previous(env, state, auto_apply, None)
}

fn save_and_apply_with_previous(
    env: &AdapterEnv,
    state: &mut State,
    auto_apply: bool,
    previous: Option<&PreviousMcp>,
) -> Result<()> {
    state::save_state_to(&env.paths, state)?;
    state.apply_errors.clear();
    if auto_apply {
        state.apply_errors = apply_state(env, state, previous, |_| true)?.errors;
    }
    Ok(())
}

pub fn get_graph(env: &AdapterEnv) -> Result<GraphSnapshot> {
    let state = load_detected(env)?;
    build_graph(env, &state)
}

pub fn get_state(env: &AdapterEnv) -> Result<State> {
    load_detected(env)
}

/// Resolve the directory an agent writes its managed artifacts into.
pub fn agent_write_dir(env: &AdapterEnv, agent_id: &str) -> Result<String> {
    let state = load_detected(env)?;
    let agent = state
        .agents
        .get(agent_id)
        .ok_or_else(|| CoreError::msg(format!("agent not found: {agent_id}")))?;
    let dir = adapters::agent_write_dir(env, agent)?;
    Ok(store::path_string(&dir))
}

/// Plugins installed for an agent's client, read live from the client's own
/// registry (not from icydog state).
pub fn agent_plugins(env: &AdapterEnv, agent_id: &str) -> Result<plugins::AgentPlugins> {
    let state = load_detected(env)?;
    let agent = state
        .agents
        .get(agent_id)
        .ok_or_else(|| CoreError::msg(format!("agent not found: {agent_id}")))?;
    plugins::list(env, agent)
}

/// Only track actual changes. Save before writing so cleanup can recover
/// the previous toggle even if the client write is interrupted.
pub fn set_agent_plugin_enabled(
    env: &AdapterEnv,
    agent_id: &str,
    plugin_id: &str,
    enabled: bool,
) -> Result<plugins::AgentPlugins> {
    state::with_state_lock(&env.paths, |state| {
        ensure_detected_agents(env, state);
        let agent = state
            .agents
            .get(agent_id)
            .ok_or_else(|| CoreError::msg(format!("agent not found: {agent_id}")))?;
        let previous = plugins::local_list(env, agent)?.plugins.into_iter()
            .find(|plugin| plugin.id == plugin_id)
            .map(|plugin| plugin.enabled);
        if let Some(before) = previous.filter(|before| *before != enabled) {
            state.original_plugins.entry(agent.client.clone()).or_default()
                .entry(plugin_id.to_owned()).or_insert(before);
            state::save_state_to(&env.paths, state)?;
        }
        let updated = plugins::set_enabled(env, agent, plugin_id, enabled)?;
        if let Some(saved) = state.original_plugins.get_mut(&agent.client)
            && saved.get(plugin_id) == Some(&enabled)
        {
            saved.remove(plugin_id);
            if saved.is_empty() {
                state.original_plugins.remove(&agent.client);
            }
            state::save_state_to(&env.paths, state)?;
        }
        Ok(updated)
    })
}

/// Re-scan the machine for installed global agents and adopt what is already
/// configured there: deleted global agents are restored, unmanaged skill
/// directories are moved into the store and linked back, and unmanaged MCP
/// entries are rewritten under their `icydog-` keys. Skills and MCP servers are
/// matched to their original repositories (see `classify`) so packages keep a
/// GitHub source. A second run is a no-op.
pub(crate) fn refresh_from_mcp(env: &AdapterEnv, client: &str) -> Result<GraphSnapshot> {
    let exe = std::env::current_exe()?;
    refresh_inner(env, &classify::curl_get, Some((client, &exe)))
}

/// Inject a deterministic, offline classifier in isolated integration tests.
#[doc(hidden)]
pub fn refresh_agents_with(env: &AdapterEnv, fetch: classify::Fetch) -> Result<GraphSnapshot> {
    if env.sandbox.as_ref() != Some(&env.home) {
        return Err(CoreError::msg("Unbound discovery requires an isolated test sandbox."));
    }
    refresh_inner(env, fetch, None)
}

fn refresh_inner(
    env: &AdapterEnv,
    fetch: classify::Fetch,
    caller: Option<(&str, &Path)>,
) -> Result<GraphSnapshot> {
    let state = state::with_state_lock(&env.paths, |state| {
        // Check the live binding on every request, inside the write lock.
        // A long-lived stdio server may have been paused or disconnected.
        if let Some((client, exe)) = caller
            && (state.uninstall_prepared
                || !active_self_binding(state, client)
                || !adapters::detect_global_clients(env).contains(&client)
                || adapters::self_mcp_for_client(env, client, exe).state != "ok")
        {
            return Err(CoreError::msg("Bind and enable icydog MCP for this Agent in the desktop app, then restart the Agent."));
        }
        legacy::retire(env, state)?;
        let release_error = crate::codex_repl::release_on_refresh(env, state).err();
        let packages_before = state.packages.len();
        for client in adapters::detect_global_clients(env) {
            state.ignored_agents.remove(&format!("{client}:global"));
        }
        ensure_detected_agents(env, state);
        // 接管步骤内部按客户端容错并逐步保存 state：之后某个客户端读取失败也不会
        // 让已经移入 store 的 skill 或已重写的 MCP 条目在 state 中丢失。
        adopt_existing_skills(env, state, fetch);
        adopt_existing_mcps(env, state, fetch);
        save_and_apply(env, state, true)?;
        if let Some(err) = release_error {
            tracing::warn!("refresh: {err}");
            state.apply_errors.push(err.to_string());
        }
        tracing::info!(
            "refresh: {} packages ({} adopted), {} configs",
            state.packages.len(),
            state.packages.len().saturating_sub(packages_before),
            state.configs.len()
        );
        Ok(state.clone())
    })?;
    build_graph(env, &state)
}

fn unique_config_name(state: &State, package: &str) -> String {
    let mut name = format!("{package}-default");
    let mut index = 2;
    while state.configs.contains_key(&name) {
        name = format!("{package}-default-{index}");
        index += 1;
    }
    name
}

fn skill_name_taken(env: &AdapterEnv, state: &State, name: &str) -> bool {
    let store_dir = env.paths.store_dir();
    state.packages.iter().any(|(package_name, package)| {
        package.kind == PackageKind::Skill
            && store::skill_entries(&store_dir.join(package_name), package_name)
                .map(|entries| entries.iter().any(|(skill, _)| skill == name))
                .unwrap_or(false)
    })
}

fn adopt_binding(state: &mut State, agent_id: &str, package: &str, config_name: &str) {
    state.configs.insert(
        config_name.to_string(),
        Config {
            package: package.to_string(),
            enabled: true,
            disabled_skills: Vec::new(),
        },
    );
    if let Some(agent) = state.agents.get_mut(agent_id) {
        agent.configs.push(config_name.to_string());
    }
}

fn adopt_existing_skills(env: &AdapterEnv, state: &mut State, fetch: classify::Fetch) {
    for client in adapters::supported_clients() {
        let agent_id = format!("{client}:global");
        if !state.agents.contains_key(&agent_id) {
            continue;
        }
        let skills = match adapters::unmanaged_global_skills(env, client) {
            Ok(items) => items,
            Err(err) => {
                tracing::warn!("refresh: skip skills on {client}: {err}");
                continue;
            }
        };
        let candidates: Vec<(String, PathBuf)> = skills
            .into_iter()
            .filter(|(name, path)| {
                !state.packages.contains_key(name)
                    && !skill_name_taken(env, state, name)
                    && store::validate_package_name(name).is_ok()
                    && store::can_adopt_skill(path)
            })
            .collect();
        for group in classify::classify_skills(env, candidates, fetch) {
            let available = !state.packages.contains_key(&group.package_name)
                && store::validate_package_name(&group.package_name).is_ok()
                && !skill_name_taken(env, state, &group.package_name);
            if available {
                adopt_skill_group(env, state, &agent_id, &group);
            } else if group.items.len() > 1 {
                for (name, path) in group.items {
                    let single = classify::SkillGroup {
                        package_name: name.clone(),
                        source: classify::GroupSource::Local,
                        items: vec![(name, path)],
                    };
                    adopt_skill_group(env, state, &agent_id, &single);
                }
            }
        }
    }
}

fn adopt_skill_group(
    env: &AdapterEnv,
    state: &mut State,
    agent_id: &str,
    group: &classify::SkillGroup,
) {
    let package_name = group.package_name.as_str();
    // 兜底：同名包或 skill 已被前面的分组占用时跳过，避免覆盖 state 或写冲突链接。
    if package_name.eq_ignore_ascii_case(adapters::SELF_MCP_PACKAGE)
        || state.packages.contains_key(package_name)
        || env.paths.store_dir().join(package_name).try_exists().unwrap_or(true)
        || group
            .items
            .iter()
            .any(|(name, _)| skill_name_taken(env, state, name))
    {
        return;
    }
    let staged = if group.items.len() == 1 {
        store::stage_local_package(
            &store::path_string(&group.items[0].1),
            ".",
            &env.paths.cache_dir(),
        )
    } else {
        store::stage_skill_dirs(&group.items, &env.paths.cache_dir())
    };
    let Ok(staged) = staged else {
        return;
    };
    let digest = staged.digest.clone();
    let dest = env.paths.store_dir().join(package_name);
    if staged.commit_into(&dest).is_err() {
        return;
    }
    // Keep originals independent of package updates. Write recovery metadata
    // before moving the directory. A failed rename (including across volumes)
    // leaves the user's original in place instead of deleting it.
    let client = state.agents[agent_id].client.clone();
    let mut removed = 0usize;
    for (name, path) in &group.items {
        // One repository may contribute skills from both Codex roots.
        let origin = adapters::skill_origin(env, &client, path);
        let backup = env.paths.root.join("original-skills").join(origin);
        let original = backup.join(name);
        if store::validate_package_name(name).is_err()
            || fs::create_dir_all(&backup).is_err()
            || fs::symlink_metadata(&original).is_ok()
            || state.adopted_skills.get(origin).is_some_and(|m| m.contains_key(name))
        {
            continue;
        }
        state.adopted_skills.entry(origin.to_owned()).or_default()
            .insert(name.clone(), package_name.to_owned());
        if state::save_state_to(&env.paths, state).is_err()
            || fs::rename(path, &original).is_err()
        {
            state.adopted_skills.get_mut(origin).unwrap().remove(name);
            tracing::warn!("refresh: could not preserve original skill {name} for {client}");
            continue;
        }
        removed += 1;
    }
    if removed == 0 {
        let _ = fs::remove_dir_all(&dest);
        return;
    }
    if removed < group.items.len() {
        // 部分目录删除失败（如被占用）时保留已接管的部分，剩余目录下次刷新再处理。
        tracing::warn!(
            "adopt skill group {package_name}: removed {removed}/{} original directories",
            group.items.len()
        );
    }
    let source = match &group.source {
        classify::GroupSource::Repo { repo, path } => PackageSource::Github {
            repo: repo.clone(),
            path: path.clone(),
        },
        classify::GroupSource::Local => PackageSource::Local {
            path: store::path_string(&group.items[0].1),
        },
    };
    let config_name = unique_config_name(state, package_name);
    state.packages.insert(
        package_name.to_string(),
        Package {
            kind: PackageKind::Skill,
            source,
            commit: None,
            digest,
        },
    );
    adopt_binding(state, agent_id, package_name, &config_name);
    // 立即持久化：即使后续客户端出错或最终保存失败，已移入 store 的 skill 也不会丢。
    if let Err(err) = state::save_state_to(&env.paths, state) {
        tracing::warn!("adopt skill group {package_name}: failed to save state: {err}");
    }
}

fn enabled_config_for(state: &State, package: &str) -> Option<String> {
    state
        .configs
        .iter()
        .find(|(_, config)| config.package == package && config.enabled)
        .map(|(name, _)| name.clone())
}

/// A parsed manifest may lose client-specific options. Keep the original
/// native entry per client and persist it before rewriting the key.
fn take_over_mcp(
    env: &AdapterEnv,
    state: &mut State,
    client: &str,
    name: &str,
    entry: &serde_json::Value,
) -> Result<()> {
    let target = adapters::global_mcp_target(env, client)?;
    let old = mcp_config::read_entries(&target)?.unwrap_or_default();
    let key = adapters::mcp_key_for(name);
    let raw = old.get(name).ok_or_else(|| CoreError::msg("MCP changed during refresh"))?;
    let expected = mcp_config::render_entry(target.style, &key, entry)?;
    if mcp_config::parse_entry(target.style, raw) != *entry
        || old.contains_key(&key)
        || !mcp_config::can_adopt_entry(&target, name, raw)?
    {
        return Err(CoreError::msg("MCP changed or target already exists"));
    }
    let saved = serde_json::to_string(raw)?;
    let origins: Vec<_> = mcp_config::cleanup_targets(&target).iter()
        .map(|native| adapters::mcp_origin_key(client, native))
        .collect();
    if origins.iter().any(|origin| state.adopted_mcps.get(origin)
        .and_then(|map| map.get(name)).is_some_and(|v| v != &saved))
    {
        return Err(CoreError::msg("MCP original has been edited"));
    }
    for origin in origins {
        state.adopted_mcps.entry(origin).or_default().insert(name.to_owned(), saved.clone());
    }
    state::save_state_to(&env.paths, state)?;
    if mcp_config::read_entries(&target)?.as_ref() != Some(&old) {
        return Err(CoreError::msg("MCP changed during refresh"));
    }
    let mut next = old.clone();
    next.remove(name);
    next.insert(key, expected);
    mcp_config::write_entries(&target, Some(&old), &next)
}

/// Adopt another client's raw entry for a package that is already managed:
/// only when it is the same MCP server, then reuse or bind an enabled config.
fn adopt_existing_mcp_for_client(
    env: &AdapterEnv,
    state: &mut State,
    client: &str,
    agent_id: &str,
    name: &str,
    entry: &serde_json::Value,
) -> Result<()> {
    let is_mcp = state
        .packages
        .get(name)
        .is_some_and(|package| package.kind == PackageKind::Mcp);
    if !is_mcp {
        return Ok(());
    }
    let dest = env.paths.store_dir().join(name);
    if !store::mcp_manifest(&dest)
        .is_ok_and(|manifest| adapters::mcp_manifest_matches(&manifest, entry))
    {
        return Ok(());
    }
    let bound_enabled = {
        let Some(agent) = state.agents.get(agent_id) else {
            return Ok(());
        };
        agent.configs.iter().find_map(|config_name| {
            state
                .configs
                .get(config_name)
                .filter(|config| config.package == name)
                .map(|config| config.enabled)
        })
    };
    let bind_config = match bound_enabled {
        Some(true) => None,
        Some(false) => return Ok(()),
        None => match enabled_config_for(state, name) {
            Some(config_name) => Some(config_name),
            None => return Ok(()),
        },
    };
    take_over_mcp(env, state, client, name, entry)?;
    if let Some(config_name) = bind_config
        && let Some(agent) = state.agents.get_mut(agent_id)
    {
        agent.configs.push(config_name);
    }
    if let Err(err) = state::save_state_to(&env.paths, state) {
        tracing::warn!("adopt mcp {name} on {agent_id}: failed to save state: {err}");
    }
    tracing::info!("adopted mcp {name} on {agent_id} into existing package (key icydog-{name})");
    Ok(())
}

/// 把各客户端 MCP 配置里的未托管条目收进 store 并绑定回对应 Agent。
/// 单个条目/客户端失败只记日志继续，避免前面的接管因后面的错误回滚丢失。
fn adopt_existing_mcps(
    env: &AdapterEnv,
    state: &mut State,
    fetch: classify::Fetch,
) {
    let store_dir = env.paths.store_dir();
    for client in adapters::supported_clients() {
        let agent_id = format!("{client}:global");
        if !state.agents.contains_key(&agent_id) {
            continue;
        }
        let entries = match adapters::unmanaged_global_mcps(env, client) {
            Ok(items) => items,
            Err(err) => {
                tracing::warn!("refresh: skip mcp entries on {client}: {err}");
                continue;
            }
        };
        for (name, entry) in entries {
            if store::validate_package_name(&name).is_err()
                || name.eq_ignore_ascii_case(adapters::SELF_MCP_PACKAGE)
            {
                continue;
            }
            let result = if state.packages.contains_key(&name) {
                adopt_existing_mcp_for_client(env, state, client, &agent_id, &name, &entry)
            } else {
                adopt_new_mcp(env, state, &store_dir, client, &agent_id, &name, &entry, fetch)
            };
            if let Err(err) = result {
                tracing::warn!("refresh: adopt mcp {name} on {client} failed: {err}");
            }
        }
    }
}

/// 为一个新的托管 MCP 包写入快照、从客户端原生配置移除旧条目并登记绑定。
fn adopt_new_mcp(
    env: &AdapterEnv,
    state: &mut State,
    store_dir: &Path,
    client: &str,
    agent_id: &str,
    name: &str,
    entry: &serde_json::Value,
    fetch: classify::Fetch,
) -> Result<()> {
    let Ok(toml_value) = toml::Value::try_from(entry) else {
        return Ok(());
    };
    let Ok(text) = toml::to_string_pretty(&toml_value) else {
        return Ok(());
    };
    if state.configs.contains_key(name) {
        return Ok(());
    }
    let dest = store_dir.join(name);
    if dest.exists() {
        return Ok(());
    }
    fs::create_dir_all(&dest)?;
    if let Err(err) = fs::write(dest.join("mcp.toml"), text) {
        let _ = fs::remove_dir_all(&dest);
        return Err(err.into());
    }
    let digest = match store::digest_dir(&dest) {
        Ok(digest) => digest,
        Err(err) => {
            let _ = fs::remove_dir_all(&dest);
            return Err(err);
        }
    };
    if let Err(err) = take_over_mcp(env, state, client, name, entry) {
        let _ = fs::remove_dir_all(&dest);
        return Err(err);
    }
    let config_name = name.to_string();
    let source = match classify::lookup_mcp_repo(entry, fetch) {
        Some(repo) => PackageSource::Github {
            repo,
            path: ".".to_string(),
        },
        None => PackageSource::Local {
            path: store::path_string(&adapters::global_mcp_config_path(env, client)?),
        },
    };
    state.packages.insert(
        name.to_string(),
        Package {
            kind: PackageKind::Mcp,
            source,
            commit: None,
            digest,
        },
    );
    adopt_binding(state, agent_id, name, &config_name);
    // 立刻持久化，确保后续客户端出错时不会丢掉已从用户配置移除的条目。
    state::save_state_to(&env.paths, state)?;
    tracing::info!("adopted mcp {name} into package on {agent_id} (key icydog-{name})");
    Ok(())
}

// Refresh also records native MCP files and the original location of adopted
// skills as Local. Neither is an independent package directory to pull from.
fn can_update(env: &AdapterEnv, source: &PackageSource) -> bool {
    match source {
        PackageSource::Github { .. } | PackageSource::Git { .. } => true,
        PackageSource::Command { .. } => false,
        PackageSource::Local { path } => {
            let Ok(dir) = fs::canonicalize(path) else {
                return false;
            };
            dir.is_dir()
                && !fs::canonicalize(env.paths.store_dir())
                    .is_ok_and(|store| dir.starts_with(store))
        }
    }
}

fn build_graph(env: &AdapterEnv, state: &State) -> Result<GraphSnapshot> {
    let mut packages = Vec::new();
    let mut configs = Vec::new();
    let mut agents = Vec::new();
    let mut edges = Vec::new();
    let mut diagnostics = Vec::new();

    for (pkg_name, package) in &state.packages {
        let dir = env.paths.store_dir().join(pkg_name);
        let mut skill_names = Vec::new();
        let mut skill_descriptions = BTreeMap::new();
        if package.kind == PackageKind::Skill && dir.is_dir() {
            match store::skill_entries(&dir, pkg_name) {
                Ok(entries) => {
                    for (name, path) in entries {
                        skill_descriptions.insert(name.clone(), store::skill_description(&path));
                        skill_names.push(name);
                    }
                }
                Err(err) => diagnostics.push(Diagnostic {
                    level: "error".to_string(),
                    message: format!("包 {pkg_name} 快照不可用: {err}"),
                }),
            }
        }
        let config_count = state
            .configs
            .values()
            .filter(|config| config.package == *pkg_name)
            .count();
        let reference_count = state
            .agents
            .values()
            .filter(|agent| {
                agent.configs.iter().any(|config_name| {
                    state
                        .configs
                        .get(config_name)
                        .is_some_and(|config| config.package == *pkg_name)
                })
            })
            .count();
        packages.push(PackageNode {
            id: format!("pkg:{pkg_name}"),
            name: pkg_name.clone(),
            kind: package.kind,
            source_label: package.source.label(),
            can_update: can_update(env, &package.source),
            digest: package.digest.clone(),
            commit: package.commit.clone(),
            skill_names,
            skill_descriptions,
            config_count,
            reference_count,
        });
        if !dir.is_dir() {
            diagnostics.push(Diagnostic {
                level: "error".to_string(),
                message: format!("包快照缺失: {pkg_name}"),
            });
        }
    }

    for (config_name, config) in &state.configs {
        let package_kind = state
            .packages
            .get(&config.package)
            .map(|p| p.kind)
            .unwrap_or_default();
        if !state.packages.contains_key(&config.package) {
            diagnostics.push(Diagnostic {
                level: "error".to_string(),
                message: format!("配置 {config_name} 引用了不存在的包: {}", config.package),
            });
        }
        let agent_count = state
            .agents
            .values()
            .filter(|a| a.configs.contains(config_name))
            .count();
        let config_node_id = format!("cfg:{config_name}");
        configs.push(ConfigNode {
            id: config_node_id.clone(),
            name: config_name.clone(),
            package: config.package.clone(),
            package_kind,
            enabled: config.enabled,
            disabled_skills: config.disabled_skills.clone(),
            agent_count,
        });
        if state.packages.contains_key(&config.package) {
            edges.push(GraphEdge {
                id: format!("select:{}->{}", config.package, config_name),
                source: format!("pkg:{}", config.package),
                target: config_node_id.clone(),
                kind: "select".to_string(),
            });
        }
    }

    for (agent_id, agent) in &state.agents {
        let mut project_clients = Vec::new();
        let (status, message) =
            adapters::inspect_agent_with_clients(env, state, agent, &mut project_clients);
        let label_suffix = match agent.scope {
            AgentScope::Global => "全局".to_string(),
            AgentScope::Project => agent
                .target
                .as_deref()
                .and_then(|t| Path::new(t).file_name())
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| "项目".to_string()),
        };
        let label = format!("{} · {label_suffix}", adapters::client_label(&agent.client));
        let write_target = adapters::agent_write_dir(env, agent)
            .ok()
            .map(|dir| store::path_string(&dir))
            .or_else(|| agent.target.clone());
        agents.push(AgentNode {
            id: format!("agent:{agent_id}"),
            label,
            client: agent.client.clone(),
            client_label: adapters::client_label(&agent.client).to_string(),
            scope: agent.scope,
            target: agent.target.clone(),
            write_target,
            project_clients,
            configs: agent.configs.clone(),
            status: status.clone(),
            message,
        });
        for config_name in &agent.configs {
            if !state.configs.contains_key(config_name) {
                continue;
            }
            edges.push(GraphEdge {
                id: format!("apply:{config_name}->{agent_id}"),
                source: format!("cfg:{config_name}"),
                target: format!("agent:{agent_id}"),
                kind: "apply".to_string(),
            });
        }
        if status == "conflict" {
            diagnostics.push(Diagnostic {
                level: "error".to_string(),
                message: format!("Agent {agent_id} 存在冲突"),
            });
        }
    }

    Ok(GraphSnapshot {
        packages,
        configs,
        agents,
        edges,
        diagnostics,
        apply_errors: state.apply_errors.clone(),
    })
}

fn derive_package_name(name: Option<String>, source: &PackageSource) -> String {
    if let Some(name) = name.filter(|n| !n.trim().is_empty()) {
        return name.trim().to_string();
    }
    let candidate = match source {
        PackageSource::Local { path } => Path::new(path)
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default(),
        PackageSource::Github { repo, path } => {
            let sub = path.trim_matches('/');
            if sub.is_empty() || sub == "." {
                repo.rsplit('/').next().unwrap_or(repo).to_string()
            } else {
                sub.rsplit('/').next().unwrap_or(sub).to_string()
            }
        }
        PackageSource::Git { url, path } => {
            let sub = path.trim_matches('/');
            if !sub.is_empty() && sub != "." {
                sub.rsplit('/').next().unwrap_or(sub).to_string()
            } else {
                url.trim_end_matches('/')
                    .trim_end_matches(".git")
                    .rsplit('/')
                    .next()
                    .unwrap_or("package")
                    .to_string()
            }
        }
        PackageSource::Command { command } => store::command_package_name(command),
    };
    store::sanitize_id(&candidate)
}

fn duplicate_skill_owner(
    env: &AdapterEnv,
    state: &State,
    package_name: &str,
    staged: &store::StagedPackage,
    staged_skill_names: &[String],
) -> Option<String> {
    if staged.kind != PackageKind::Skill {
        return None;
    }
    let store_dir = env.paths.store_dir();
    for (existing_name, package) in &state.packages {
        if package.kind != PackageKind::Skill {
            continue;
        }
        if existing_name == package_name {
            if package.digest == staged.digest {
                return Some(existing_name.clone());
            }
            continue;
        }
        if package.digest == staged.digest {
            return Some(existing_name.clone());
        }
        let Ok(entries) = store::skill_entries(&store_dir.join(existing_name), existing_name) else {
            continue;
        };
        if !entries.is_empty()
            && !staged_skill_names.is_empty()
            && staged_skill_names
                .iter()
                .all(|name| entries.iter().any(|(entry_name, _)| entry_name == name))
        {
            return Some(existing_name.clone());
        }
    }
    None
}

fn stage_source(env: &AdapterEnv, source: &PackageSource) -> Result<store::StagedPackage> {
    match source {
        PackageSource::Local { path } => {
            store::stage_local_package(path, ".", &env.paths.cache_dir())
        }
        PackageSource::Command { command } => {
            store::stage_command_package(command, &env.paths.cache_dir())
        }
        _ => {
            let latest = store::latest_remote_tag(source, &env.paths.cache_dir())?;
            store::stage_git_package(source, latest.as_deref(), &env.paths.cache_dir())
        }
    }
}

fn import_source(input: &str, subpath: Option<String>) -> Result<PackageSource> {
    if let Some(tokens) = store::command_tokens(input) {
        if let Some(repo) = store::command_repo(&tokens) {
            return store::parse_source(&repo, subpath);
        }
        return Ok(PackageSource::Command {
            command: input.trim().to_string(),
        });
    }
    store::parse_source(input, subpath)
}

fn replace_store_snapshot(
    env: &AdapterEnv,
    state: &State,
    package_name: &str,
    staged: store::StagedPackage,
) -> Result<Option<PreviousMcp>> {
    let dest = env.paths.store_dir().join(package_name);
    let previous = if staged.kind == PackageKind::Mcp {
        match adapters::preflight_mcp_snapshot(env, state, package_name, &staged.dir) {
            Ok(previous) => previous,
            Err(err) => {
                staged.discard();
                return Err(err);
            }
        }
    } else {
        None
    };
    let mut backup: Option<PathBuf> = None;
    if dest.exists() {
        let backup_dir = env.paths.cache_dir().join("tmp").join(format!(
            "backup-{}-{}",
            store::sanitize_id(package_name),
            std::process::id()
        ));
        if let Some(parent) = backup_dir.parent() {
            fs::create_dir_all(parent)?;
        }
        if backup_dir.exists() {
            let _ = fs::remove_dir_all(&backup_dir);
        }
        fs::rename(&dest, &backup_dir)?;
        backup = Some(backup_dir);
    }
    if let Err(err) = staged.commit_into(&dest) {
        if let Some(backup_dir) = backup {
            let _ = fs::rename(backup_dir, &dest);
        }
        return Err(err);
    }
    if let Some(backup_dir) = backup {
        let _ = fs::remove_dir_all(backup_dir);
    }
    Ok(previous)
}

pub fn import_package(
    env: &AdapterEnv,
    input: &str,
    name: Option<String>,
    subpath: Option<String>,
) -> Result<ImportOutcome> {
    let source = import_source(input, subpath)?;
    let explicit_name = name
        .as_deref()
        .map(str::trim)
        .is_some_and(|value| !value.is_empty());
    let staged = stage_source(env, &source)?;

    let mut package_name = derive_package_name(name, &source);
    if !explicit_name {
        if let Some(default_name) = staged.default_name.as_deref() {
            package_name = store::sanitize_id(default_name);
        } else if let Some(prefix) = store::bundle_name_prefix(&staged.dir) {
            package_name = store::sanitize_id(&prefix);
        }
    }
    if let Err(err) = store::validate_package_name(&package_name) {
        staged.discard();
        return Err(err);
    }
    if package_name.eq_ignore_ascii_case(adapters::SELF_MCP_PACKAGE) {
        staged.discard();
        return Err(CoreError::msg(
            "package name icydog is reserved for icydog's own MCP server",
        ));
    }
    let kind = staged.kind;
    let staged_skill_names: Vec<String> = if kind == PackageKind::Skill {
        store::skill_entries(&staged.dir, &package_name)
            .map(|entries| entries.into_iter().map(|(entry_name, _)| entry_name).collect())
            .unwrap_or_default()
    } else {
        Vec::new()
    };

    let mut pending = Some(staged);
    let locked = state::with_state_lock(&env.paths, |state| {
        ensure_detected_agents(env, state);
        // State keys are case-sensitive but the store volume may not be.
        // Another spelling of a package, or an unregistered directory, must
        // never be moved aside and then discarded as an update backup.
        let updated = state.packages.contains_key(&package_name);
        if !updated && env.paths.store_dir().join(&package_name).try_exists()? {
            return Err(CoreError::msg(format!(
                "refusing to overwrite unregistered package directory: {package_name}"
            )));
        }
        if let Some(existing) = state.packages.get(&package_name)
            && existing.kind != kind
        {
            return Err(CoreError::msg(format!(
                "package {package_name} already exists with a different kind"
            )));
        }
        if kind == PackageKind::Skill {
            let staged = pending.as_ref().expect("staged package present");
            if let Some(owner) = duplicate_skill_owner(
                env,
                state,
                &package_name,
                staged,
                &staged_skill_names,
            ) {
                return Ok((Some(owner), false, None, state.clone()));
            }
        }
        let needs_mcp_config = kind == PackageKind::Mcp
            && !state
                .configs
                .values()
                .any(|config| config.package == package_name);
        if needs_mcp_config && state.configs.contains_key(&package_name) {
            return Err(CoreError::msg(format!(
                "config already exists: {package_name}"
            )));
        }
        let staged = pending.take().expect("staged package present");
        let digest = staged.digest.clone();
        let commit = staged.commit.clone();
        let previous = replace_store_snapshot(env, state, &package_name, staged)?;
        state.packages.insert(
            package_name.clone(),
            Package {
                kind,
                source: source.clone(),
                commit,
                digest,
            },
        );
        if needs_mcp_config {
            state.configs.insert(
                package_name.clone(),
                Config {
                    package: package_name.clone(),
                    enabled: true,
                    disabled_skills: Vec::new(),
                },
            );
        }
        save_and_apply_with_previous(env, state, true, previous.as_ref())?;
        let created_config = needs_mcp_config.then(|| package_name.clone());
        Ok((None, updated, created_config, state.clone()))
    });
    if let Some(staged) = pending {
        staged.discard();
    }
    let (already_imported_into, updated, created_config, state) = locked?;
    let snapshot = build_graph(env, &state)?;
    match &already_imported_into {
        Some(owner) => tracing::info!("import {input}: skill already imported into {owner}"),
        None => tracing::info!("imported package {package_name} ({kind:?}) updated={updated}"),
    }
    Ok(ImportOutcome {
        snapshot,
        already_imported_into,
        created_config,
        updated,
    })
}

pub fn check_package_update(env: &AdapterEnv, package_name: &str) -> Result<UpdateOutcome> {
    let existing_state = load_detected(env)?;
    let existing = existing_state
        .packages
        .get(package_name)
        .cloned()
        .ok_or_else(|| CoreError::msg(format!("package not found: {package_name}")))?;
    if !can_update(env, &existing.source) {
        return Err(CoreError::msg(format!(
            "no independent update source: {package_name}"
        )));
    }
    let staged = stage_source(env, &existing.source)?;
    if staged.kind != existing.kind {
        staged.discard();
        return Err(CoreError::msg(format!(
            "package {package_name} changed kind in source"
        )));
    }
    let digest = staged.digest.clone();
    let commit = staged.commit.clone();
    let mut pending = Some(staged);
    let locked = state::with_state_lock(&env.paths, |state| {
        ensure_detected_agents(env, state);
        let current = state
            .packages
            .get(package_name)
            .ok_or_else(|| CoreError::msg(format!("package not found: {package_name}")))?;
        if current.kind != existing.kind {
            return Err(CoreError::msg(format!(
                "package {package_name} changed kind in source"
            )));
        }
        // Downloading happens outside the lock. A newer import or update must
        // not be rolled back when an earlier network request finishes last.
        if current.source != existing.source
            || (current.digest != existing.digest && current.digest != digest)
        {
            return Err(CoreError::msg(format!(
                "package changed during update: {package_name}"
            )));
        }
        if current.digest == digest {
            return Ok((false, state.clone()));
        }
        let staged = pending.take().expect("staged package present");
        let previous = replace_store_snapshot(env, state, package_name, staged)?;
        let package = state
            .packages
            .get_mut(package_name)
            .ok_or_else(|| CoreError::msg(format!("package not found: {package_name}")))?;
        package.digest = digest.clone();
        package.commit = commit.clone();
        save_and_apply_with_previous(env, state, true, previous.as_ref())?;
        Ok((true, state.clone()))
    });
    if let Some(staged) = pending {
        staged.discard();
    }
    let (updated, state) = locked?;
    let snapshot = build_graph(env, &state)?;
    if updated {
        tracing::info!("updated package {package_name}");
    } else {
        tracing::info!("package {package_name} already up to date");
    }
    Ok(UpdateOutcome { snapshot, updated })
}

pub fn create_config(env: &AdapterEnv, name: &str, package: &str) -> Result<GraphSnapshot> {
    store::validate_package_name(name)?;
    let state = state::with_state_lock(&env.paths, |state| {
        ensure_detected_agents(env, state);
        if state.configs.contains_key(name) {
            return Err(CoreError::msg(format!("config already exists: {name}")));
        }
        let package_kind = state
            .packages
            .get(package)
            .map(|package| package.kind)
            .ok_or_else(|| CoreError::msg(format!("package not found: {package}")))?;
        if package_kind == PackageKind::Mcp {
            if name != package {
                return Err(CoreError::msg(format!(
                    "mcp config name must match package name: {package}"
                )));
            }
            if let Some((existing, _)) = state
                .configs
                .iter()
                .find(|(_, config)| config.package == package)
            {
                return Err(CoreError::msg(format!(
                    "package {package} already has a config: {existing}"
                )));
            }
        }
        state.configs.insert(
            name.to_string(),
            Config {
                package: package.to_string(),
                enabled: true,
                disabled_skills: Vec::new(),
            },
        );
        save_and_apply(env, state, true)?;
        Ok(state.clone())
    })?;
    tracing::info!("created config {name} for package {package}");
    build_graph(env, &state)
}

fn verify_global_mcp(env: &AdapterEnv, client: &str, package: &str, enabled: bool) -> Result<()> {
    let target = adapters::global_mcp_target(env, client)?;
    let entries = mcp_config::read_entries(&target)?.unwrap_or_default();
    let key = adapters::mcp_key_for(package);
    let expected = if enabled {
        let manifest = store::mcp_manifest(&env.paths.store_dir().join(package))?;
        let entry = if package == adapters::SELF_MCP_PACKAGE {
            adapters::scoped_self(manifest, client)
        } else {
            manifest
        };
        Some(mcp_config::render_entry(target.style, &key, &entry)?)
    } else {
        None
    };
    if entries.get(&key) != expected.as_ref() {
        return Err(CoreError::msg(format!("MCP configuration not synchronized: {key}")));
    }
    Ok(())
}

pub fn set_config_enabled(env: &AdapterEnv, name: &str, enabled: bool) -> Result<GraphSnapshot> {
    let state = state::with_state_lock(&env.paths, |state| {
        ensure_detected_agents(env, state);
        let config = state
            .configs
            .get_mut(name)
            .ok_or_else(|| CoreError::msg(format!("config not found: {name}")))?;
        config.enabled = enabled;
        let package = config.package.clone();
        save_and_apply(env, state, true)?;
        if state.packages.get(&package).is_some_and(|p| p.kind == PackageKind::Mcp) {
            // Saving the requested state alone does not prove the client file
            // changed. A same-name entry edited outside icydog must stay intact.
            for (id, agent) in &state.agents {
                if agent.scope != AgentScope::Global
                    || !agent.configs.iter().any(|c| c == name)
                    || state.apply_errors.iter().any(|e| e.starts_with(&format!("{id}: ")))
                {
                    continue;
                }
                if let Err(err) = verify_global_mcp(env, &agent.client, &package, enabled) {
                    tracing::warn!("MCP readback on {id}: {err}");
                    state.apply_errors.push(format!("{id}: {err}"));
                }
            }
        }
        Ok(state.clone())
    })?;
    tracing::info!("config {name} enabled={enabled}");
    build_graph(env, &state)
}

pub fn rename_config(env: &AdapterEnv, name: &str, new_name: &str) -> Result<GraphSnapshot> {
    let new_name = new_name.trim();
    store::validate_package_name(new_name)?;
    let state = state::with_state_lock(&env.paths, |state| {
        ensure_detected_agents(env, state);
        if !state.configs.contains_key(name) {
            return Err(CoreError::msg(format!("config not found: {name}")));
        }
        let is_mcp = state
            .configs
            .get(name)
            .and_then(|config| state.packages.get(&config.package))
            .is_some_and(|package| package.kind == PackageKind::Mcp);
        if is_mcp {
            return Err(CoreError::msg(format!("mcp config cannot be renamed: {name}")));
        }
        if name == new_name {
            return Err(CoreError::msg(format!("config name unchanged: {name}")));
        }
        if state.configs.contains_key(new_name) {
            return Err(CoreError::msg(format!("config already exists: {new_name}")));
        }
        let config = state
            .configs
            .remove(name)
            .ok_or_else(|| CoreError::msg(format!("config not found: {name}")))?;
        state.configs.insert(new_name.to_string(), config);
        for agent in state.agents.values_mut() {
            for bound in agent.configs.iter_mut() {
                if bound == name {
                    *bound = new_name.to_string();
                }
            }
        }
        save_and_apply(env, state, false)?;
        Ok(state.clone())
    })?;
    tracing::info!("renamed config {name} -> {new_name}");
    build_graph(env, &state)
}

pub fn set_config_skill_enabled(
    env: &AdapterEnv,
    name: &str,
    skill: &str,
    enabled: bool,
) -> Result<GraphSnapshot> {
    let state = state::with_state_lock(&env.paths, |state| {
        ensure_detected_agents(env, state);
        let package_name = state
            .configs
            .get(name)
            .ok_or_else(|| CoreError::msg(format!("config not found: {name}")))?
            .package
            .clone();
        let package_kind = state
            .packages
            .get(&package_name)
            .map(|package| package.kind)
            .ok_or_else(|| CoreError::msg(format!("package not found: {package_name}")))?;
        if package_kind != PackageKind::Skill {
            return Err(CoreError::msg(format!(
                "package {package_name} is not a skill package"
            )));
        }
        let package_dir = env.paths.store_dir().join(&package_name);
        let entries = store::skill_entries(&package_dir, &package_name)?;
        if !entries.iter().any(|(entry_name, _)| entry_name == skill) {
            return Err(CoreError::msg(format!(
                "skill {skill} not found in package {package_name}"
            )));
        }
        let config = state
            .configs
            .get_mut(name)
            .ok_or_else(|| CoreError::msg(format!("config not found: {name}")))?;
        if enabled {
            config.disabled_skills.retain(|item| item != skill);
        } else if !config.disabled_skills.iter().any(|item| item == skill) {
            config.disabled_skills.push(skill.to_string());
        }
        save_and_apply(env, state, true)?;
        Ok(state.clone())
    })?;
    tracing::info!("config {name} skill {skill} enabled={enabled}");
    build_graph(env, &state)
}

pub fn delete_config(env: &AdapterEnv, name: &str) -> Result<GraphSnapshot> {
    let state = state::with_state_lock(&env.paths, |state| {
        ensure_detected_agents(env, state);
        if !state.configs.contains_key(name) {
            return Err(CoreError::msg(format!("config not found: {name}")));
        }
        if let Some((agent_id, _)) = state
            .agents
            .iter()
            .find(|(_, agent)| agent.configs.iter().any(|c| c == name))
        {
            return Err(CoreError::msg(format!(
                "config {name} is still bound to agent {agent_id}"
            )));
        }
        state.configs.remove(name);
        save_and_apply(env, state, true)?;
        Ok(state.clone())
    })?;
    tracing::info!("deleted config {name}");
    build_graph(env, &state)
}

pub fn delete_package(env: &AdapterEnv, package: &str) -> Result<GraphSnapshot> {
    // 名字校验兜底，防止被手工改坏的 state 让下面拼接的 store 路径逃逸到目录外。
    store::validate_package_name(package)?;
    let state = state::with_state_lock(&env.paths, |state| {
        ensure_detected_agents(env, state);
        if !state.packages.contains_key(package) {
            return Err(CoreError::msg(format!("package not found: {package}")));
        }
        if let Some((config_name, _)) = state.configs.iter().find(|(_, c)| c.package == package) {
            return Err(CoreError::msg(format!(
                "package {package} is still used by config {config_name}"
            )));
        }
        state.packages.remove(package);
        state.legacy_packages.remove(package);
        state::save_state_to(&env.paths, state)?;
        let dir = env.paths.store_dir().join(package);
        if dir.is_dir() {
            let _ = fs::remove_dir_all(&dir);
        }
        Ok(state.clone())
    })?;
    tracing::info!("deleted package {package}");
    build_graph(env, &state)
}

pub fn delete_agent(env: &AdapterEnv, agent_id: &str) -> Result<GraphSnapshot> {
    let state = state::with_state_lock(&env.paths, |state| {
        ensure_detected_agents(env, state);
        let agent = state
            .agents
            .get(agent_id)
            .cloned()
            .ok_or_else(|| CoreError::msg(format!("agent not found: {agent_id}")))?;
        let can_clean = match (agent.scope, agent.target.as_deref()) {
            (AgentScope::Project, Some(target)) => Path::new(target).is_dir(),
            (AgentScope::Project, None) => false,
            (AgentScope::Global, _) => true,
        };
        if can_clean {
            // 裸 `icydog` 键（自身 MCP）不在 `icydog-` 前缀清理范围内，需先单独移除。
            let bound_self = agent.configs.iter().any(|name| {
                state
                    .configs
                    .get(name)
                    .is_some_and(|config| config.package == adapters::SELF_MCP_PACKAGE)
            });
            if bound_self {
                adapters::remove_self_mcp_entry(env, state, &agent)?;
            }
            let mut cleaned = agent.clone();
            cleaned.configs.clear();
            adapters::apply_agent(env, state, &cleaned)?;
        }
        state.agents.remove(agent_id);
        if agent.scope == AgentScope::Global {
            state.ignored_agents.insert(agent_id.to_string());
        }
        state::save_state_to(&env.paths, state)?;
        Ok(state.clone())
    })?;
    tracing::info!("deleted agent {agent_id}");
    build_graph(env, &state)
}

pub fn bind_agent_config(
    env: &AdapterEnv,
    agent_id: &str,
    config_name: &str,
) -> Result<GraphSnapshot> {
    let state = state::with_state_lock(&env.paths, |state| {
        ensure_detected_agents(env, state);
        let config = state
            .configs
            .get(config_name)
            .ok_or_else(|| CoreError::msg(format!("config not found: {config_name}")))?
            .clone();
        let agent = state
            .agents
            .get_mut(agent_id)
            .ok_or_else(|| CoreError::msg(format!("agent not found: {agent_id}")))?;
        if agent.configs.iter().any(|c| c == config_name) {
            return Err(CoreError::msg(format!(
                "agent {agent_id} already bound to config {config_name}"
            )));
        }
        for existing in &agent.configs {
            if let Some(existing_config) = state.configs.get(existing)
                && existing_config.package == config.package
            {
                return Err(CoreError::msg(format!(
                    "agent {agent_id} already has a config for package {}: {existing}",
                    config.package
                )));
            }
        }
        agent.configs.push(config_name.to_string());
        save_and_apply(env, state, true)?;
        Ok(state.clone())
    })?;
    tracing::info!("bound config {config_name} to agent {agent_id}");
    build_graph(env, &state)
}

pub fn unbind_agent_config(
    env: &AdapterEnv,
    agent_id: &str,
    config_name: &str,
) -> Result<GraphSnapshot> {
    let state = state::with_state_lock(&env.paths, |state| {
        ensure_detected_agents(env, state);
        let agent = state
            .agents
            .get_mut(agent_id)
            .ok_or_else(|| CoreError::msg(format!("agent not found: {agent_id}")))?;
        let before = agent.configs.len();
        agent.configs.retain(|c| c != config_name);
        if agent.configs.len() == before {
            return Err(CoreError::msg(format!(
                "config {config_name} is not bound to agent {agent_id}"
            )));
        }
        let cleaned = agent.clone();
        if state
            .configs
            .get(config_name)
            .is_some_and(|config| config.package == adapters::SELF_MCP_PACKAGE)
        {
            adapters::remove_self_mcp_entry(env, state, &cleaned)?;
        }
        save_and_apply(env, state, true)?;
        Ok(state.clone())
    })?;
    tracing::info!("unbound config {config_name} from agent {agent_id}");
    build_graph(env, &state)
}

pub fn add_project_agent(env: &AdapterEnv, project: &str) -> Result<GraphSnapshot> {
    let cleaned = project.trim().trim_matches('"');
    let raw = PathBuf::from(cleaned);
    if !raw.is_dir() {
        return Err(CoreError::msg(format!(
            "project directory not found: {}",
            raw.display()
        )));
    }
    let target = fs::canonicalize(&raw)?;
    let target_str = store::path_string(&target);
    let agent_id = format!("{}:project:{target_str}", adapters::CLIENT_ALL);
    let state = state::with_state_lock(&env.paths, |state| {
        ensure_detected_agents(env, state);
        state.agents.entry(agent_id.clone()).or_insert_with(|| Agent {
            client: adapters::CLIENT_ALL.to_string(),
            scope: AgentScope::Project,
            target: Some(target_str.clone()),
            configs: Vec::new(),
        });
        save_and_apply(env, state, true)?;
        Ok(state.clone())
    })?;
    tracing::info!("added project agent {agent_id}");
    build_graph(env, &state)
}

/// Connect `config_name` to a project: create or reuse the project's agent
/// node (client `*`, which applies to every supported client) and bind the
/// config to it. Conflicts are validated before any mutation so a rejected
/// binding leaves no freshly created agent behind.
pub fn connect_config_to_project(
    env: &AdapterEnv,
    config_name: &str,
    project: &str,
) -> Result<GraphSnapshot> {
    let cleaned = project.trim().trim_matches('"');
    let raw = PathBuf::from(cleaned);
    if !raw.is_dir() {
        return Err(CoreError::msg(format!(
            "project directory not found: {}",
            raw.display()
        )));
    }
    let target = fs::canonicalize(&raw)?;
    let target_str = store::path_string(&target);
    let agent_id = format!("{}:project:{target_str}", adapters::CLIENT_ALL);
    let state = state::with_state_lock(&env.paths, |state| {
        ensure_detected_agents(env, state);
        let package = state
            .configs
            .get(config_name)
            .ok_or_else(|| CoreError::msg(format!("config not found: {config_name}")))?
            .package
            .clone();
        if let Some(agent) = state.agents.get(&agent_id) {
            for existing in &agent.configs {
                if existing == config_name {
                    continue;
                }
                if let Some(existing_config) = state.configs.get(existing)
                    && existing_config.package == package
                {
                    return Err(CoreError::msg(format!(
                        "agent {agent_id} already has a config for package {package}: {existing}"
                    )));
                }
            }
        }
        let agent = state.agents.entry(agent_id.clone()).or_insert_with(|| Agent {
            client: adapters::CLIENT_ALL.to_string(),
            scope: AgentScope::Project,
            target: Some(target_str.clone()),
            configs: Vec::new(),
        });
        if !agent.configs.iter().any(|c| c == config_name) {
            agent.configs.push(config_name.to_string());
        }
        save_and_apply(env, state, true)?;
        Ok(state.clone())
    })?;
    tracing::info!("connected config {config_name} to project {agent_id}");
    build_graph(env, &state)
}

/// 手动 apply：持锁读取最新 state 后应用，避免与同时进行的写操作（save_and_apply）
/// 交错改写用户配置，并记录本次创建的客户端路径以供卸载清理。
pub fn apply_all(env: &AdapterEnv) -> Result<ApplyReport> {
    state::with_state_lock(&env.paths, |state| {
        ensure_detected_agents(env, state);
        apply_state(env, state, None, |_| true)
    })
}

pub fn apply_agent_by_id(env: &AdapterEnv, agent_id: &str) -> Result<ApplyReport> {
    state::with_state_lock(&env.paths, |state| {
        ensure_detected_agents(env, state);
        let agent = state
            .agents
            .get(agent_id)
            .ok_or_else(|| CoreError::msg(format!("agent not found: {agent_id}")))?;
        let mut report = ApplyReport {
            changed: Vec::new(),
            errors: Vec::new(),
        };
        let missing = artifacts::absent(env, std::iter::once(agent));
        apply_to_report(env, state, agent_id, agent, None, &mut report);
        artifacts::remember(env, state, missing)?;
        Ok(report)
    })
}

pub fn doctor(env: &AdapterEnv, fix: bool) -> Result<DoctorReport> {
    let mut changed = Vec::new();
    let mut errors = Vec::new();
    if fix {
        let report = apply_all(env)?;
        changed = report.changed;
        errors = report.errors;
    }
    // Report what is still wrong, not stale findings from before the repair.
    let mut snapshot = get_graph(env)?;
    for agent in &snapshot.agents {
        if agent.status != "empty"
            && let Some(message) = &agent.message
        {
            snapshot.diagnostics.push(Diagnostic {
                level: if agent.status == "ok" { "info" } else { "warning" }.to_string(),
                message: format!("{}: {}", agent.label, message),
            });
        }
    }
    let report = DoctorReport {
        diagnostics: snapshot.diagnostics,
        changed,
        errors,
    };
    tracing::info!(
        "doctor (fix={fix}): {} diagnostics, {} fixed, {} errors",
        report.diagnostics.len(),
        report.changed.len(),
        report.errors.len()
    );
    Ok(report)
}

pub fn load_layout(env: &AdapterEnv) -> Result<serde_json::Value> {
    state::load_layout(&env.paths)
}

pub fn save_layout(env: &AdapterEnv, value: &serde_json::Value) -> Result<()> {
    state::save_layout(&env.paths, value)
}

/// Read-only check whether each detected global agent has icydog's own MCP
/// entry (`icydog mcp`) pointing at `command`.
pub fn self_mcp_status(env: &AdapterEnv, command: &Path) -> Vec<adapters::SelfMcpStatus> {
    let mut statuses = adapters::self_mcp_status(env, command);
    let state = state::load_state_from(&env.paths).ok();
    for item in &mut statuses {
        if item.state == "ok"
            && !state.as_ref().is_some_and(|s| active_self_binding(s, &item.client))
        {
            item.state = "missing".to_owned();
        }
    }
    statuses
}

fn active_self_binding(state: &State, client: &str) -> bool {
    state.packages.get(adapters::SELF_MCP_PACKAGE).is_some_and(|p| p.kind == PackageKind::Mcp)
        && state.agents.get(&format!("{client}:global")).is_some_and(|agent| {
            agent.scope == AgentScope::Global && agent.client == client
                && agent.configs.iter().any(|name| state.configs.get(name)
                    .is_some_and(|cfg| cfg.enabled && cfg.package == adapters::SELF_MCP_PACKAGE))
        })
}

/// Explicit desktop opt-in. Never silently add other clients.
pub fn bind_self_mcp(env: &AdapterEnv, command: &Path, client: &str) -> Result<Vec<adapters::SelfMcpStatus>> {
    ensure_self_mcp_package_inner(env, command, Registration::One(client))?;
    let statuses = self_mcp_status(env, command);
    if !statuses.iter().any(|item| item.client == client && item.state == "ok") {
        return Err(CoreError::msg(format!("MCP configuration not synchronized: {client}")));
    }
    Ok(statuses)
}

enum Registration<'a> {
    Maintain,
    One(&'a str),
    All,
}

/// Ensure icydog's own MCP server (`command mcp`) exists as a managed MCP
/// package (`icydog`) with a config bound to every detected global agent.
/// Idempotent; agents that have an unmanaged `icydog` entry with a different
/// command are left untouched and reported as conflicts.
pub fn ensure_self_mcp_package(env: &AdapterEnv, command: &Path) -> Result<()> {
    ensure_self_mcp_package_inner(env, command, Registration::All)
}

/// Upgrade only existing bindings. A clean start, disconnect or uninstall
/// must never opt the user in to a client.
pub fn maintain_self_mcp(env: &AdapterEnv, command: &Path) {
    if env.paths.state_file().exists()
        && let Err(err) = ensure_self_mcp_package_inner(env, command, Registration::Maintain)
    {
        tracing::warn!("self mcp maintenance failed: {err}");
    }
}

fn ensure_self_mcp_package_inner(env: &AdapterEnv, command: &Path, mode: Registration<'_>) -> Result<()> {
    let automatic = matches!(mode, Registration::Maintain);
    let command_str = store::path_string(command);
    let manifest = serde_json::json!({ "command": command_str, "args": ["mcp"] });
    let mut table = toml::value::Table::new();
    table.insert("command".to_string(), toml::Value::String(command_str.clone()));
    table.insert(
        "args".to_string(),
        toml::Value::Array(vec![toml::Value::String("mcp".to_string())]),
    );
    let text = toml::to_string_pretty(&toml::Value::Table(table))
        .map_err(|err| CoreError::msg(err.to_string()))?;
    state::with_state_lock(&env.paths, |state| {
        if automatic && state.uninstall_prepared {
            return Ok(());
        }
        if let Registration::One(client) = mode {
            if !adapters::detect_global_clients(env).contains(&client) {
                return Err(CoreError::msg(format!("agent not found: {client}")));
            }
            state.ignored_agents.remove(&format!("{client}:global"));
        }
        let had_legacy = state.packages.contains_key(legacy::OLD);
        legacy::retire(env, state)?;
        if automatic && !state.packages.contains_key(adapters::SELF_MCP_PACKAGE) {
            if had_legacy && !state.packages.contains_key(legacy::OLD) {
                state::save_state_to(&env.paths, state)?;
            }
            return Ok(());
        }
        state.uninstall_prepared = false;
        ensure_detected_agents(env, state);
        if state
            .packages
            .get(adapters::SELF_MCP_PACKAGE)
            .is_some_and(|package| package.kind != PackageKind::Mcp)
        {
            return Err(CoreError::msg(format!(
                "package {} already exists with a different kind",
                adapters::SELF_MCP_PACKAGE
            )));
        }
        let config_name = adapters::SELF_MCP_PACKAGE.to_string();
        if state.configs.get(&config_name).is_some_and(|c| c.package != config_name) {
            return Err(CoreError::msg(format!("config already exists: {config_name}")));
        }
        let blocked: Vec<String> = adapters::self_mcp_status(env, command)
            .into_iter()
            .filter(|item| !matches!(item.state.as_str(), "ok" | "missing"))
            .map(|item| item.client)
            .collect();
        let dest = env.paths.store_dir().join(adapters::SELF_MCP_PACKAGE);
        let previous = store::mcp_manifest(&dest).ok();
        let needs_write = previous.as_ref() != Some(&manifest);
        let had_package = state.packages.contains_key(adapters::SELF_MCP_PACKAGE);
        // An exact existing manifest is sufficient to recover lost state.
        // Never replace an unrelated snapshot while recreating the self package.
        if !had_package && needs_write && dest.try_exists()? {
            return Err(CoreError::msg(format!(
                "refusing to overwrite unregistered package directory: {config_name}"
            )));
        }
        if automatic && !needs_write {
            // Migrate the old unscoped launch command in place. No re-apply
            // here: missing registrations and unrelated files stay untouched.
            for client in adapters::detect_global_clients(env) {
                if active_self_binding(state, client)
                    && let Err(err) = upgrade_self_entry(env, client, &manifest)
                {
                    tracing::warn!("self mcp migration skipped {client}: {err}");
                }
            }
            if had_legacy && !state.packages.contains_key(legacy::OLD) {
                state::save_state_to(&env.paths, state)?;
            }
            return Ok(());
        }
        if let Registration::One(client) = mode
            && blocked.iter().any(|item| item == client)
        {
            return Err(CoreError::msg(format!("refusing to overwrite unmanaged MCP entry: {client}")));
        }
        if needs_write {
            fs::create_dir_all(&dest)?;
            fs::write(dest.join("mcp.toml"), &text)?;
        }
        if needs_write || !had_package {
            let digest = store::digest_dir(&dest)?;
            state.packages.insert(
                adapters::SELF_MCP_PACKAGE.to_string(),
                Package {
                    kind: PackageKind::Mcp,
                    source: PackageSource::Command {
                        command: format!("{command_str} mcp"),
                    },
                    commit: None,
                    digest,
                },
            );
        }
        let resuming = state.configs.get(&config_name).is_some_and(|cfg| !cfg.enabled);
        // Explicit opt-in resumes a paused shared configuration.
        // Launching the desktop must never undo the user's pause.
        if let Some(config) = state.configs.get_mut(&config_name) {
            if !automatic {
                config.enabled = true;
            }
        } else {
            state.configs.insert(
                config_name.clone(),
                Config {
                    package: config_name.clone(),
                    enabled: true,
                    disabled_skills: Vec::new(),
                },
            );
        }
        let mut to_bind: Vec<String> = Vec::new();
        for (agent_id, agent) in &state.agents {
            if automatic || agent.scope != AgentScope::Global
                || matches!(mode, Registration::One(client) if agent.client != client)
            {
                continue;
            }
            let bound = agent.configs.iter().any(|name| {
                state
                    .configs
                    .get(name)
                    .is_some_and(|config| config.package == adapters::SELF_MCP_PACKAGE)
            });
            if bound {
                continue;
            }
            if blocked.contains(&agent.client) {
                tracing::warn!("self mcp conflict on {agent_id}; leaving existing entry untouched");
                continue;
            }
            to_bind.push(agent_id.clone());
        }
        for agent_id in to_bind {
            if let Some(agent) = state.agents.get_mut(&agent_id) {
                agent.configs.push(config_name.clone());
            }
            tracing::info!("bound self mcp config {config_name} to {agent_id}");
        }
        let previous = previous
            .filter(|_| had_package && needs_write)
            .map(|manifest| PreviousMcp {
                key: adapters::SELF_MCP_KEY.to_string(),
                manifest,
            });
        // Connecting one client must not reapply other agents or projects.
        // A resumed config or a moved executable affects its existing bindings.
        save_and_apply(env, state, false)?;
        state.apply_errors = apply_state(env, state, previous.as_ref(), |agent| {
            let selected = match mode {
                Registration::One(client) => agent.scope == AgentScope::Global && agent.client == client,
                Registration::All => true,
                Registration::Maintain => false,
            };
            selected || ((resuming || needs_write) && agent.configs.contains(&config_name))
        })?.errors;
        tracing::info!("ensured self mcp package {} at {}", adapters::SELF_MCP_PACKAGE, command_str);
        Ok(())
    })
}

fn upgrade_self_entry(env: &AdapterEnv, client: &str, manifest: &serde_json::Value) -> Result<()> {
    let target = adapters::global_mcp_target(env, client)?;
    let Some(old) = mcp_config::read_entries(&target)? else { return Ok(()) };
    let key = adapters::SELF_MCP_KEY;
    let previous = mcp_config::render_entry(target.style, key, manifest)?;
    if old.get(key) == Some(&previous) {
        let scoped = adapters::scoped_self(manifest.clone(), client);
        let mut new = old.clone();
        new.insert(key.into(), mcp_config::render_entry(target.style, key, &scoped)?);
        mcp_config::write_entries(&target, Some(&old), &new)?;
    }
    Ok(())
}

/// Ensure icydog's own MCP package is created and bound, then report each
/// detected global agent's entry status. Conflicting unmanaged entries are
/// left untouched and reported as conflicts.
pub fn register_self_mcp(env: &AdapterEnv, command: &Path) -> Vec<adapters::SelfMcpStatus> {
    if let Err(err) = ensure_self_mcp_package(env, command) {
        tracing::warn!("self mcp registration failed: {err}");
    }
    let statuses = adapters::self_mcp_status(env, command);
    for item in &statuses {
        match item.state.as_str() {
            "ok" => tracing::info!("self mcp ready {} in {}", item.client, item.path),
            "conflict" => tracing::warn!("self mcp conflict {} in {}", item.client, item.path),
            other => tracing::warn!(
                "self mcp {} {}: {}",
                other,
                item.client,
                item.message.as_deref().unwrap_or_default()
            ),
        }
    }
    statuses
}

/// Stop automatic registration before the first native write. On failure the
/// original bindings and recovery records stay on disk for a safe retry.
pub fn prepare_uninstall(env: &AdapterEnv) -> Result<()> {
    if !env.paths.state_file().try_exists()? {
        return Ok(());
    }
    state::with_state_lock(&env.paths, |state| {
        if state.uninstall_prepared
            && state.packages.is_empty()
            && state.configs.is_empty()
            && state.agents.is_empty()
            && state.created_paths.is_empty()
            && state.created_sections.is_empty()
            && state.original_plugins.is_empty()
            && state.adopted_mcps.is_empty()
            && state.adopted_skills.is_empty()
        {
            return Ok(());
        }
        state.uninstall_prepared = true;
        state::save_state_to(&env.paths, state)?;
        legacy::retire(env, state)?;
        uninstall::restore(env, state)?;
        artifacts::cleanup(env, state)?;
        uninstall::archive(&env.paths, state)
    })
}

/// 还原所有 Agent 配置并保留已分发的 Skill：
/// - 把客户端 skills 目录里所有指向 store 的托管链接复制回实体目录并删除链接；
/// - 删除各客户端 MCP 配置里 icydog 写入的 `icydog-*` 与自身 `icydog` 条目，保留用户条目；
/// - 清理项目 `.git/info/exclude` 中的托管路径；
/// - 只清空还原成功的 Agent 的绑定，保留失败项以便重试；
///
/// 不会在还原后自动 apply，避免又把链接和 MCP 条目写回去。
pub fn restore_all(env: &AdapterEnv) -> Result<RestoreReport> {
    let (state, changed, errors) = state::with_state_lock(&env.paths, |state| {
        ensure_detected_agents(env, state);
        let mut changed = Vec::new();
        let mut errors = Vec::new();
        let mut failed = std::collections::BTreeSet::new();
        // 扫描所有受支持客户端（不只 state 里的 Agent），以便清理超出 state 记录的残留托管产物。
        for client in adapters::supported_clients() {
            let agent = Agent {
                client: (*client).to_string(),
                scope: AgentScope::Global,
                target: None,
                configs: Vec::new(),
            };
            let report = adapters::restore_agent(env, state, &agent);
            let id = format!("{client}:global");
            if !report.errors.is_empty() {
                failed.insert(id.clone());
            }
            changed.extend(report.changed.into_iter().map(|item| format!("{id}: {item}")));
            errors.extend(report.errors.into_iter().map(|item| format!("{id}: {item}")));
        }
        let projects: Vec<(String, Agent)> = state
            .agents
            .iter()
            .filter(|(_, agent)| agent.scope == AgentScope::Project)
            .map(|(id, agent)| (id.clone(), agent.clone()))
            .collect();
        for (id, agent) in projects {
            let report = adapters::restore_agent(env, state, &agent);
            if !report.errors.is_empty() {
                failed.insert(id.clone());
            }
            changed.extend(report.changed.into_iter().map(|item| format!("{id}: {item}")));
            errors.extend(report.errors.into_iter().map(|item| format!("{id}: {item}")));
        }
        for (id, agent) in &mut state.agents {
            if !failed.contains(id) {
                agent.configs.clear();
            }
        }
        state.apply_errors.clear();
        state::save_state_to(&env.paths, state)?;
        Ok((state.clone(), changed, errors))
    })?;
    let snapshot = build_graph(env, &state)?;
    tracing::info!(
        "restore all: {} changed, {} errors",
        changed.len(),
        errors.len()
    );
    for error in &errors {
        tracing::warn!("restore error: {error}");
    }
    Ok(RestoreReport {
        snapshot,
        changed,
        errors,
    })
}

pub fn paths_for(env: &AdapterEnv) -> &IcydogPaths {
    &env.paths
}
