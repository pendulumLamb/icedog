use crate::adapters::{self, AdapterEnv};
use crate::error::{CoreError, Result};
use crate::model::*;
use crate::state::{self, IcedogPaths};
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
pub struct ImportOutcome {
    pub snapshot: GraphSnapshot,
    pub already_imported_into: Option<String>,
    pub updated: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateOutcome {
    pub snapshot: GraphSnapshot,
    pub updated: bool,
}

fn ensure_detected_agents(env: &AdapterEnv, state: &mut State) {
    for client in adapters::detect_global_clients(env) {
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

fn apply_all_state(env: &AdapterEnv, state: &State) -> ApplyReport {
    let mut changed = Vec::new();
    let mut errors = Vec::new();
    for (id, agent) in &state.agents {
        match adapters::apply_agent(env, state, agent) {
            Ok(items) => {
                for item in items {
                    changed.push(format!("{id}: {item}"));
                }
            }
            Err(err) => errors.push(format!("{id}: {err}")),
        }
    }
    ApplyReport { changed, errors }
}

pub fn get_graph(env: &AdapterEnv) -> Result<GraphSnapshot> {
    let state = load_detected(env)?;
    build_graph(env, &state)
}

pub fn get_state(env: &AdapterEnv) -> Result<State> {
    load_detected(env)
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
            if let Ok(entries) = store::skill_entries(&dir, pkg_name) {
                for (name, path) in entries {
                    skill_descriptions.insert(name.clone(), store::skill_description(&path));
                    skill_names.push(name);
                }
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
        edges.push(GraphEdge {
            id: format!("select:{}->{}", config.package, config_name),
            source: format!("pkg:{}", config.package),
            target: config_node_id.clone(),
            kind: "select".to_string(),
        });
    }

    for (agent_id, agent) in &state.agents {
        let (status, message) = adapters::inspect_agent(env, state, agent);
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
        agents.push(AgentNode {
            id: format!("agent:{agent_id}"),
            label,
            client: agent.client.clone(),
            client_label: adapters::client_label(&agent.client).to_string(),
            scope: agent.scope,
            target: agent.target.clone(),
            configs: agent.configs.clone(),
            status: status.clone(),
            message,
        });
        for config_name in &agent.configs {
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
    })
}

fn derive_package_name(input: &str, name: Option<String>, source: &PackageSource) -> String {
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
    let _ = input;
    store::sanitize_id(&candidate)
}

fn commit_state_and_snapshot(
    env: &AdapterEnv,
    state: &mut State,
    auto_apply: bool,
) -> Result<GraphSnapshot> {
    state::save_state_to(&env.paths, state)?;
    if auto_apply {
        let _ = apply_all_state(env, state);
    }
    build_graph(env, state)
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
    package_name: &str,
    staged: store::StagedPackage,
) -> Result<()> {
    let dest = env.paths.store_dir().join(package_name);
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
    Ok(())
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
    let existing_state = load_detected(env)?;

    let staged = stage_source(env, &source)?;

    let mut package_name = derive_package_name(input, name, &source);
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
    let existing_kind = existing_state.packages.get(&package_name).map(|p| p.kind);
    let package_name = package_name.as_str();
    let kind = staged.kind;
    if let Some(existing_kind) = existing_kind {
        if existing_kind != kind {
            staged.discard();
            return Err(CoreError::msg(format!(
                "package {package_name} already exists with a different kind"
            )));
        }
    }
    if kind == PackageKind::Skill {
        let staged_skill_names: Vec<String> = store::skill_entries(&staged.dir, package_name)
            .map(|entries| entries.into_iter().map(|(entry_name, _)| entry_name).collect())
            .unwrap_or_default();
        if let Some(owner) = duplicate_skill_owner(
            env,
            &existing_state,
            package_name,
            &staged,
            &staged_skill_names,
        ) {
            staged.discard();
            let snapshot = build_graph(env, &existing_state)?;
            return Ok(ImportOutcome {
                snapshot,
                already_imported_into: Some(owner),
                updated: false,
            });
        }
    }
    let updated = existing_kind.is_some();
    let digest = staged.digest.clone();
    let commit = staged.commit.clone();
    replace_store_snapshot(env, package_name, staged)?;

    let mut state = state::with_state_lock(&env.paths, |state| {
        ensure_detected_agents(env, state);
        state.packages.insert(
            package_name.to_string(),
            Package {
                kind,
                source: source.clone(),
                commit: commit.clone(),
                digest: digest.clone(),
            },
        );
        state::save_state_to(&env.paths, state)?;
        Ok(state.clone())
    })?;
    let snapshot = commit_state_and_snapshot(env, &mut state, true)?;
    Ok(ImportOutcome {
        snapshot,
        already_imported_into: None,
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
    let staged = stage_source(env, &existing.source)?;
    if staged.kind != existing.kind {
        staged.discard();
        return Err(CoreError::msg(format!(
            "package {package_name} changed kind in source"
        )));
    }
    if staged.digest == existing.digest {
        staged.discard();
        let snapshot = build_graph(env, &existing_state)?;
        return Ok(UpdateOutcome {
            snapshot,
            updated: false,
        });
    }
    let digest = staged.digest.clone();
    let commit = staged.commit.clone();
    replace_store_snapshot(env, package_name, staged)?;
    let mut state = state::with_state_lock(&env.paths, |state| {
        ensure_detected_agents(env, state);
        let package = state
            .packages
            .get_mut(package_name)
            .ok_or_else(|| CoreError::msg(format!("package not found: {package_name}")))?;
        package.digest = digest.clone();
        package.commit = commit.clone();
        state::save_state_to(&env.paths, state)?;
        Ok(state.clone())
    })?;
    let snapshot = commit_state_and_snapshot(env, &mut state, true)?;
    Ok(UpdateOutcome {
        snapshot,
        updated: true,
    })
}

pub fn create_config(env: &AdapterEnv, name: &str, package: &str) -> Result<GraphSnapshot> {
    store::validate_package_name(name)?;
    let mut state = state::with_state_lock(&env.paths, |state| {
        ensure_detected_agents(env, state);
        if state.configs.contains_key(name) {
            return Err(CoreError::msg(format!("config already exists: {name}")));
        }
        if !state.packages.contains_key(package) {
            return Err(CoreError::msg(format!("package not found: {package}")));
        }
        state.configs.insert(
            name.to_string(),
            Config {
                package: package.to_string(),
                enabled: true,
                disabled_skills: Vec::new(),
            },
        );
        state::save_state_to(&env.paths, state)?;
        Ok(state.clone())
    })?;
    commit_state_and_snapshot(env, &mut state, true)
}

pub fn set_config_enabled(env: &AdapterEnv, name: &str, enabled: bool) -> Result<GraphSnapshot> {
    let mut state = state::with_state_lock(&env.paths, |state| {
        let config = state
            .configs
            .get_mut(name)
            .ok_or_else(|| CoreError::msg(format!("config not found: {name}")))?;
        config.enabled = enabled;
        state::save_state_to(&env.paths, state)?;
        Ok(state.clone())
    })?;
    commit_state_and_snapshot(env, &mut state, true)
}

pub fn rename_config(env: &AdapterEnv, name: &str, new_name: &str) -> Result<GraphSnapshot> {
    let new_name = new_name.trim();
    store::validate_package_name(new_name)?;
    let mut state = state::with_state_lock(&env.paths, |state| {
        ensure_detected_agents(env, state);
        if !state.configs.contains_key(name) {
            return Err(CoreError::msg(format!("config not found: {name}")));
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
        state::save_state_to(&env.paths, state)?;
        Ok(state.clone())
    })?;
    commit_state_and_snapshot(env, &mut state, false)
}

pub fn set_config_skill_enabled(
    env: &AdapterEnv,
    name: &str,
    skill: &str,
    enabled: bool,
) -> Result<GraphSnapshot> {
    let mut state = state::with_state_lock(&env.paths, |state| {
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
        state::save_state_to(&env.paths, state)?;
        Ok(state.clone())
    })?;
    commit_state_and_snapshot(env, &mut state, true)
}

pub fn delete_config(env: &AdapterEnv, name: &str) -> Result<GraphSnapshot> {
    let mut state = state::with_state_lock(&env.paths, |state| {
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
        state::save_state_to(&env.paths, state)?;
        Ok(state.clone())
    })?;
    commit_state_and_snapshot(env, &mut state, true)
}

pub fn delete_package(env: &AdapterEnv, package: &str) -> Result<GraphSnapshot> {
    let state = state::with_state_lock(&env.paths, |state| {
        if !state.packages.contains_key(package) {
            return Err(CoreError::msg(format!("package not found: {package}")));
        }
        if let Some((config_name, _)) = state.configs.iter().find(|(_, c)| c.package == package) {
            return Err(CoreError::msg(format!(
                "package {package} is still used by config {config_name}"
            )));
        }
        state.packages.remove(package);
        state::save_state_to(&env.paths, state)?;
        Ok(state.clone())
    })?;
    let dir = env.paths.store_dir().join(package);
    if dir.is_dir() {
        let _ = fs::remove_dir_all(&dir);
    }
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
        let mut cleaned = agent.clone();
        cleaned.configs.clear();
        adapters::apply_agent(env, state, &cleaned)?;
        state.agents.remove(agent_id);
        if agent.scope == AgentScope::Global {
            state.ignored_agents.insert(agent_id.to_string());
        }
        state::save_state_to(&env.paths, state)?;
        Ok(state.clone())
    })?;
    build_graph(env, &state)
}

pub fn bind_agent_config(
    env: &AdapterEnv,
    agent_id: &str,
    config_name: &str,
) -> Result<GraphSnapshot> {
    let mut state = state::with_state_lock(&env.paths, |state| {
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
            if let Some(existing_config) = state.configs.get(existing) {
                if existing_config.package == config.package {
                    return Err(CoreError::msg(format!(
                        "agent {agent_id} already has a config for package {}: {existing}",
                        config.package
                    )));
                }
            }
        }
        agent.configs.push(config_name.to_string());
        state::save_state_to(&env.paths, state)?;
        Ok(state.clone())
    })?;
    commit_state_and_snapshot(env, &mut state, true)
}

pub fn unbind_agent_config(
    env: &AdapterEnv,
    agent_id: &str,
    config_name: &str,
) -> Result<GraphSnapshot> {
    let mut state = state::with_state_lock(&env.paths, |state| {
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
        state::save_state_to(&env.paths, state)?;
        Ok(state.clone())
    })?;
    commit_state_and_snapshot(env, &mut state, true)
}

pub fn add_project_agent(env: &AdapterEnv, client: &str, project: &str) -> Result<GraphSnapshot> {
    if !adapters::is_supported_client(client) {
        return Err(CoreError::msg(format!("unsupported client: {client}")));
    }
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
    let agent_id = format!("{client}:project:{target_str}");
    let mut state = state::with_state_lock(&env.paths, |state| {
        ensure_detected_agents(env, state);
        state.agents.entry(agent_id.clone()).or_insert_with(|| Agent {
            client: client.to_string(),
            scope: AgentScope::Project,
            target: Some(target_str.clone()),
            configs: Vec::new(),
        });
        state::save_state_to(&env.paths, state)?;
        Ok(state.clone())
    })?;
    commit_state_and_snapshot(env, &mut state, true)
}

pub fn apply_all(env: &AdapterEnv) -> Result<ApplyReport> {
    let state = load_detected(env)?;
    Ok(apply_all_state(env, &state))
}

pub fn apply_agent_by_id(env: &AdapterEnv, agent_id: &str) -> Result<ApplyReport> {
    let state = load_detected(env)?;
    let agent = state
        .agents
        .get(agent_id)
        .ok_or_else(|| CoreError::msg(format!("agent not found: {agent_id}")))?;
    let mut report = ApplyReport {
        changed: Vec::new(),
        errors: Vec::new(),
    };
    match adapters::apply_agent(env, &state, agent) {
        Ok(items) => {
            for item in items {
                report.changed.push(format!("{agent_id}: {item}"));
            }
        }
        Err(err) => report.errors.push(format!("{agent_id}: {err}")),
    }
    Ok(report)
}

pub fn doctor(env: &AdapterEnv, fix: bool) -> Result<DoctorReport> {
    let mut snapshot = get_graph(env)?;
    let mut changed = Vec::new();
    let mut errors = Vec::new();
    for agent in &snapshot.agents {
        if let Some(message) = &agent.message {
            snapshot.diagnostics.push(Diagnostic {
                level: if agent.status == "ok" { "info" } else { "warning" }.to_string(),
                message: format!("{}: {}", agent.label, message),
            });
        }
    }
    if fix {
        let report = apply_all(env)?;
        changed = report.changed;
        errors = report.errors;
    }
    Ok(DoctorReport {
        diagnostics: snapshot.diagnostics,
        changed,
        errors,
    })
}

pub fn load_layout(env: &AdapterEnv) -> Result<serde_json::Value> {
    state::load_layout(&env.paths)
}

pub fn save_layout(env: &AdapterEnv, value: &serde_json::Value) -> Result<()> {
    state::save_layout(&env.paths, value)
}

pub fn paths_for(env: &AdapterEnv) -> &IcedogPaths {
    &env.paths
}
