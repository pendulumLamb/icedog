use crate::error::{CoreError, Result};
use crate::model::{Agent, AgentScope, PackageKind, State};
use crate::state::{atomic_write, IcedogPaths};
use crate::store;
use std::fs;
use std::path::{Path, PathBuf};

pub const CLIENT_KIMI: &str = "kimi-code";
pub const CLIENT_CLAUDE: &str = "claude-code";
/// Client of project-scoped agents: applies to every supported client.
pub const CLIENT_ALL: &str = "*";
pub const MCP_KEY_PREFIX: &str = "icedog-";
/// Package name and MCP key of icedog's own server entry (`icedog mcp`).
pub const SELF_MCP_PACKAGE: &str = "icedog";
pub const SELF_MCP_KEY: &str = "icedog";

/// Managed MCP key for a package: icedog's own package uses the bare
/// `icedog` key so agents see it as `icedog`, every other package uses the
/// `icedog-<package>` namespace.
pub fn mcp_key_for(package: &str) -> String {
    if package == SELF_MCP_PACKAGE {
        SELF_MCP_KEY.to_string()
    } else {
        format!("{MCP_KEY_PREFIX}{package}")
    }
}

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SelfMcpStatus {
    pub client: String,
    pub client_label: String,
    pub path: String,
    /// `ok` / `missing` / `conflict` / `error`.
    pub state: String,
    pub message: Option<String>,
}

#[derive(Debug, Clone)]
pub struct AdapterEnv {
    pub real_home: PathBuf,
    pub home: PathBuf,
    pub paths: IcedogPaths,
    pub sandbox: Option<PathBuf>,
}

impl AdapterEnv {
    pub fn current() -> Self {
        let real_home = dirs::home_dir().unwrap_or_else(|| PathBuf::from("."));
        let state_dir = crate::state_dir();
        let paths = IcedogPaths::new(state_dir);
        let sandbox = crate::target_sandbox_dir();
        let home = match &sandbox {
            Some(root) => root.clone(),
            None => real_home.clone(),
        };
        Self {
            real_home,
            home,
            paths,
            sandbox,
        }
    }

    pub fn for_test(root: &Path) -> Self {
        let paths = IcedogPaths::new(root.join("icedog"));
        let real_home = root.join("real-home");
        let home = root.join("home");
        let _ = fs::create_dir_all(&real_home);
        let _ = fs::create_dir_all(&home);
        Self {
            real_home,
            home,
            paths,
            sandbox: None,
        }
    }

    fn kimi_root(&self) -> PathBuf {
        if self.sandbox.is_none()
            && let Some(value) = std::env::var_os("KIMI_CODE_HOME").filter(|value| !value.is_empty())
        {
            return PathBuf::from(value);
        }
        self.home.join(".kimi-code")
    }
}

pub fn supported_clients() -> [&'static str; 2] {
    [CLIENT_KIMI, CLIENT_CLAUDE]
}

pub fn is_supported_client(client: &str) -> bool {
    supported_clients().contains(&client)
}

pub fn client_label(client: &str) -> &str {
    match client {
        CLIENT_KIMI => "Kimi Code",
        CLIENT_CLAUDE => "Claude Code",
        CLIENT_ALL => "项目",
        _ => client,
    }
}

pub fn detect_global_clients(env: &AdapterEnv) -> Vec<&'static str> {
    let mut clients = Vec::new();
    if env.real_home.join(".kimi-code").exists() {
        clients.push(CLIENT_KIMI);
    }
    if env.real_home.join(".claude").exists() || env.real_home.join(".claude.json").exists() {
        clients.push(CLIENT_CLAUDE);
    }
    clients
}

fn global_agent(client: &str) -> Agent {
    Agent {
        client: client.to_string(),
        scope: AgentScope::Global,
        target: None,
        configs: Vec::new(),
    }
}

fn is_link_entry(path: &Path) -> bool {
    if fs::symlink_metadata(path)
        .map(|meta| meta.file_type().is_symlink())
        .unwrap_or(false)
    {
        return true;
    }
    #[cfg(windows)]
    {
        junction::exists(path).unwrap_or(false)
    }
    #[cfg(not(windows))]
    {
        false
    }
}

/// Existing skill directories under the client's global skill dir that icedog
/// does not manage yet (real directories only; links are left alone).
pub fn unmanaged_global_skills(env: &AdapterEnv, client: &str) -> Result<Vec<(String, PathBuf)>> {
    let agent = global_agent(client);
    let dir = skill_dir_for(env, &agent, client)?;
    let store_dir = env.paths.store_dir();
    let mut out = Vec::new();
    let Ok(entries) = fs::read_dir(&dir) else {
        return Ok(out);
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') {
            continue;
        }
        let path = entry.path();
        if is_link_entry(&path) || managed_link_target(&path, &store_dir).is_some() {
            continue;
        }
        if path.is_dir() && store::is_skill_dir(&path) {
            out.push((name, path));
        }
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(out)
}

/// MCP servers already configured in the client's global MCP file that icedog
/// does not manage (keys without the `icedog-` prefix, excluding icedog's own
/// `icedog` entry).
pub fn unmanaged_global_mcps(
    env: &AdapterEnv,
    client: &str,
) -> Result<Vec<(String, serde_json::Value)>> {
    let agent = global_agent(client);
    let path = mcp_config_path_for(env, &agent, client)?;
    let Some(doc) = read_mcp_doc(&path)? else {
        return Ok(Vec::new());
    };
    let Some(servers) = doc.get("mcpServers").and_then(|value| value.as_object()) else {
        return Ok(Vec::new());
    };
    Ok(servers
        .iter()
        .filter(|(key, _)| !key.starts_with(MCP_KEY_PREFIX) && key.as_str() != SELF_MCP_KEY)
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect())
}

fn matches_self_mcp(existing: &serde_json::Value, command: &Path) -> bool {
    let expected = serde_json::json!([ "mcp" ]);
    existing.get("command").and_then(|value| value.as_str())
        == Some(store::path_string(command).as_str())
        && existing.get("args") == Some(&expected)
}

fn self_mcp_for_client(env: &AdapterEnv, client: &str, command: &Path) -> SelfMcpStatus {
    let mut status = SelfMcpStatus {
        client: client.to_string(),
        client_label: client_label(client).to_string(),
        path: String::new(),
        state: "error".to_string(),
        message: None,
    };
    let path = match global_mcp_config_path(env, client) {
        Ok(path) => path,
        Err(err) => {
            status.message = Some(err.to_string());
            return status;
        }
    };
    status.path = store::path_string(&path);
    let doc = match read_mcp_doc(&path) {
        Ok(Some(doc)) => doc,
        Ok(None) => serde_json::json!({}),
        Err(err) => {
            status.state = "conflict".to_string();
            status.message = Some(err.to_string());
            return status;
        }
    };
    if doc
        .get("mcpServers")
        .is_some_and(|servers| !servers.is_object())
    {
        status.state = "conflict".to_string();
        status.message = Some(format!("mcpServers must be an object in {}", path.display()));
        return status;
    }
    let existing = doc
        .get("mcpServers")
        .and_then(|servers| servers.get(SELF_MCP_KEY));
    match existing {
        Some(entry) if matches_self_mcp(entry, command) => {
            status.state = "ok".to_string();
        }
        Some(entry) => {
            status.state = "conflict".to_string();
            status.message = Some(format!(
                "command: {}",
                entry.get("command").and_then(|value| value.as_str()).unwrap_or("?")
            ));
        }
        None => {
            status.state = "missing".to_string();
        }
    }
    status
}

/// Whether each detected global agent already has icedog's own MCP entry
/// pointing at `command` (`ok` / `missing` / `conflict` / `error`). Read-only.
pub fn self_mcp_status(env: &AdapterEnv, command: &Path) -> Vec<SelfMcpStatus> {
    detect_global_clients(env)
        .into_iter()
        .map(|client| self_mcp_for_client(env, client, command))
        .collect()
}

pub fn global_mcp_config_path(env: &AdapterEnv, client: &str) -> Result<PathBuf> {
    mcp_config_path_for(env, &global_agent(client), client)
}

/// Remove a non-managed MCP entry from the client's global MCP file so the
/// adopted entry can be rewritten under its `icedog-` key.
pub fn remove_global_mcp_entry(env: &AdapterEnv, client: &str, key: &str) -> Result<()> {
    let path = global_mcp_config_path(env, client)?;
    let Some(mut doc) = read_mcp_doc(&path)? else {
        return Ok(());
    };
    let Some(servers) = doc
        .get_mut("mcpServers")
        .and_then(|value| value.as_object_mut())
    else {
        return Ok(());
    };
    if servers.remove(key).is_some() {
        let text = serde_json::to_string_pretty(&doc)? + "\n";
        atomic_write(&path, text.as_bytes())?;
    }
    Ok(())
}

pub fn project_target(agent: &Agent) -> Result<PathBuf> {
    let path = match &agent.target {
        Some(path) if !path.trim().is_empty() => PathBuf::from(path),
        _ => return Err(CoreError::msg("project agent is missing target path")),
    };
    if !path.is_dir() {
        return Err(CoreError::msg(format!(
            "project directory not found: {}",
            path.display()
        )));
    }
    Ok(path)
}

/// Directory that represents where an agent's managed artifacts are written:
/// the project directory for project agents, the client's global config root
/// for global agents.
pub fn agent_write_dir(env: &AdapterEnv, agent: &Agent) -> Result<PathBuf> {
    match agent.scope {
        AgentScope::Project => project_target(agent),
        AgentScope::Global => match agent.client.as_str() {
            CLIENT_CLAUDE => Ok(env.home.join(".claude")),
            CLIENT_KIMI => Ok(env.kimi_root()),
            other => Err(CoreError::msg(format!("unsupported client: {other}"))),
        },
    }
}

/// Clients an agent writes to: a project agent with the wildcard client
/// targets every supported client.
fn agent_clients(agent: &Agent) -> Result<Vec<&'static str>> {
    if agent.client == CLIENT_ALL {
        if agent.scope == AgentScope::Project {
            return Ok(supported_clients().to_vec());
        }
        return Err(CoreError::msg(format!("unsupported client: {}", agent.client)));
    }
    validate_client(&agent.client)?;
    Ok(supported_clients()
        .into_iter()
        .filter(|client| *client == agent.client)
        .collect())
}

fn skill_dir_for(env: &AdapterEnv, agent: &Agent, client: &str) -> Result<PathBuf> {
    match (client, agent.scope) {
        (CLIENT_KIMI, AgentScope::Global) => Ok(env.kimi_root().join("skills")),
        (CLIENT_KIMI, AgentScope::Project) => {
            Ok(project_target(agent)?.join(".kimi-code").join("skills"))
        }
        (CLIENT_CLAUDE, AgentScope::Global) => Ok(env.home.join(".claude").join("skills")),
        (CLIENT_CLAUDE, AgentScope::Project) => {
            Ok(project_target(agent)?.join(".claude").join("skills"))
        }
        _ => Err(CoreError::msg(format!("unsupported client: {client}"))),
    }
}

fn mcp_config_path_for(env: &AdapterEnv, agent: &Agent, client: &str) -> Result<PathBuf> {
    match (client, agent.scope) {
        (CLIENT_KIMI, AgentScope::Global) => Ok(env.kimi_root().join("mcp.json")),
        (CLIENT_KIMI, AgentScope::Project) => {
            Ok(project_target(agent)?.join(".kimi-code").join("mcp.json"))
        }
        (CLIENT_CLAUDE, AgentScope::Global) => Ok(env.home.join(".claude.json")),
        (CLIENT_CLAUDE, AgentScope::Project) => Ok(project_target(agent)?.join(".mcp.json")),
        _ => Err(CoreError::msg(format!("unsupported client: {client}"))),
    }
}

struct TargetPaths {
    skill_dir: PathBuf,
    mcp_path: PathBuf,
}

fn target_paths(env: &AdapterEnv, agent: &Agent) -> Result<Vec<TargetPaths>> {
    let mut targets = Vec::new();
    for client in agent_clients(agent)? {
        targets.push(TargetPaths {
            skill_dir: skill_dir_for(env, agent, client)?,
            mcp_path: mcp_config_path_for(env, agent, client)?,
        });
    }
    Ok(targets)
}

fn validate_client(client: &str) -> Result<()> {
    if is_supported_client(client) {
        Ok(())
    } else {
        Err(CoreError::msg(format!("unsupported client: {client}")))
    }
}

struct DesiredSkill {
    name: String,
    version_dir: PathBuf,
}

struct DesiredMcp {
    key: String,
    entry: serde_json::Value,
}

struct Desired {
    skills: Vec<DesiredSkill>,
    mcps: Vec<DesiredMcp>,
}

fn desired_for_agent(env: &AdapterEnv, state: &State, agent: &Agent) -> Result<Desired> {
    let store_dir = env.paths.store_dir();
    let mut skills = Vec::new();
    let mut mcps = Vec::new();
    let mut seen_packages: Vec<&str> = Vec::new();
    for config_name in &agent.configs {
        let config = state
            .configs
            .get(config_name)
            .ok_or_else(|| CoreError::msg(format!("config not found: {config_name}")))?;
        if seen_packages.contains(&config.package.as_str()) {
            return Err(CoreError::msg(format!(
                "multiple configs for package {}: {config_name}",
                config.package
            )));
        }
        seen_packages.push(config.package.as_str());
        if !config.enabled {
            continue;
        }
        let package = state
            .packages
            .get(&config.package)
            .ok_or_else(|| CoreError::msg(format!("package not found: {}", config.package)))?;
        let version_dir = store_dir.join(&config.package);
        if !version_dir.is_dir() {
            return Err(CoreError::msg(format!(
                "package snapshot missing on disk: {}",
                version_dir.display()
            )));
        }
        match package.kind {
            PackageKind::Skill => {
                for (name, dir) in store::skill_entries(&version_dir, &config.package)? {
                    if config.disabled_skills.iter().any(|skill| skill == &name) {
                        continue;
                    }
                    if skills.iter().any(|item: &DesiredSkill| item.name == name) {
                        return Err(CoreError::msg(format!(
                            "skill name conflicts with another package: {name}"
                        )));
                    }
                    skills.push(DesiredSkill {
                        name,
                        version_dir: dir,
                    });
                }
            }
            PackageKind::Mcp => {
                let entry = store::mcp_manifest(&version_dir)?;
                mcps.push(DesiredMcp {
                    key: mcp_key_for(&config.package),
                    entry,
                });
            }
        }
    }
    Ok(Desired { skills, mcps })
}

fn path_lexists(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok()
}

fn link_target(path: &Path) -> Option<PathBuf> {
    #[cfg(windows)]
    {
        if junction::exists(path).ok()? {
            let target = junction::get_target(path).ok()?;
            return Some(fs::canonicalize(&target).unwrap_or(target));
        }
        fs::read_link(path).ok().map(|t| {
            let resolved = if t.is_absolute() {
                t
            } else {
                path.parent().unwrap_or_else(|| Path::new(".")).join(t)
            };
            fs::canonicalize(&resolved).unwrap_or(resolved)
        })
    }
    #[cfg(not(windows))]
    {
        let raw = fs::read_link(path).ok()?;
        let resolved = if raw.is_absolute() {
            raw
        } else {
            path.parent().unwrap_or_else(|| Path::new(".")).join(raw)
        };
        Some(fs::canonicalize(&resolved).unwrap_or(resolved))
    }
}

fn managed_link_target(path: &Path, store_dir: &Path) -> Option<PathBuf> {
    let target = link_target(path)?;
    let store_canon = fs::canonicalize(store_dir).ok()?;
    if target.starts_with(&store_canon) {
        Some(target)
    } else {
        None
    }
}

fn create_dir_link(target: &Path, link: &Path) -> Result<()> {
    if let Some(parent) = link.parent() {
        fs::create_dir_all(parent)?;
    }
    #[cfg(windows)]
    {
        junction::create(target, link).map_err(|e| {
            CoreError::msg(format!(
                "failed to create junction {} -> {}: {e}",
                link.display(),
                target.display()
            ))
        })?;
    }
    #[cfg(not(windows))]
    {
        std::os::unix::fs::symlink(target, link)?;
    }
    Ok(())
}

fn remove_dir_link(path: &Path) -> Result<()> {
    #[cfg(windows)]
    {
        if junction::exists(path).unwrap_or(false) {
            junction::delete(path)?;
            // Removing the reparse point leaves an empty directory behind.
            let _ = fs::remove_dir(path);
        } else {
            fs::remove_dir(path)?;
        }
    }
    #[cfg(not(windows))]
    {
        fs::remove_file(path)?;
    }
    Ok(())
}

fn read_mcp_doc(path: &Path) -> Result<Option<serde_json::Value>> {
    if !path.exists() {
        return Ok(None);
    }
    let text = fs::read_to_string(path)?;
    if text.trim().is_empty() {
        return Ok(Some(serde_json::json!({})));
    }
    let value: serde_json::Value = serde_json::from_str(&text)
        .map_err(|e| CoreError::msg(format!("invalid JSON in {}: {e}", path.display())))?;
    if !value.is_object() {
        return Err(CoreError::msg(format!(
            "MCP config root must be an object: {}",
            path.display()
        )));
    }
    Ok(Some(value))
}

fn mcp_servers_map<'a>(
    doc: &'a mut serde_json::Value,
    path: &Path,
) -> Result<&'a mut serde_json::Map<String, serde_json::Value>> {
    let object = doc
        .as_object_mut()
        .ok_or_else(|| CoreError::msg(format!("MCP config root must be an object: {}", path.display())))?;
    let servers = object
        .entry("mcpServers")
        .or_insert_with(|| serde_json::Value::Object(serde_json::Map::new()));
    servers.as_object_mut().ok_or_else(|| {
        CoreError::msg(format!(
            "mcpServers must be an object in {}",
            path.display()
        ))
    })
}

fn inspect_skill_link(
    link_path: &Path,
    expected_dir: &Path,
    store_dir: &Path,
) -> (Status, Option<String>) {
    if !path_lexists(link_path) {
        return (Status::Missing, Some(format!("缺少 skill: {}", link_path.display())));
    }
    let Some(managed) = managed_link_target(link_path, store_dir) else {
        return (
            Status::Conflict,
            Some(format!(
                "目标已存在且不是 icedog 管理的链接: {}",
                link_path.display()
            )),
        );
    };
    let expected = fs::canonicalize(expected_dir).unwrap_or_else(|_| expected_dir.to_path_buf());
    if managed != expected {
        return (
            Status::Drifted,
            Some(format!("链接指向不正确: {}", link_path.display())),
        );
    }
    (Status::Ok, None)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Status {
    Ok = 0,
    Missing = 1,
    Drifted = 2,
    Conflict = 3,
}

impl Status {
    fn as_str(&self) -> &'static str {
        match self {
            Status::Ok => "ok",
            Status::Missing => "missing",
            Status::Drifted => "drifted",
            Status::Conflict => "conflict",
        }
    }
}

fn scan_stale_links(
    skills_dir: &Path,
    desired: &Desired,
    store_dir: &Path,
    dir_status: &mut Status,
    messages: &mut Vec<String>,
) {
    let desired_names: Vec<&str> = desired.skills.iter().map(|s| s.name.as_str()).collect();
    if let Ok(entries) = fs::read_dir(skills_dir) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if desired_names.contains(&name.as_str()) {
                continue;
            }
            let path = entry.path();
            if managed_link_target(&path, store_dir).is_some() {
                if *dir_status < Status::Drifted {
                    *dir_status = Status::Drifted;
                }
                messages.push(format!("存在多余的托管 skill 链接: {path:?}"));
            }
        }
    }
}

fn inspect_skill_entries(
    target: &TargetPaths,
    desired: &Desired,
    store_dir: &Path,
    status: &mut Status,
    messages: &mut Vec<String>,
) {
    let mut dir_status = Status::Ok;
    for item in &desired.skills {
        let link_path = target.skill_dir.join(&item.name);
        let (item_status, message) = inspect_skill_link(&link_path, &item.version_dir, store_dir);
        if item_status > dir_status {
            dir_status = item_status;
        }
        if let Some(message) = message {
            messages.push(message);
        }
    }
    if dir_status < Status::Conflict {
        scan_stale_links(
            &target.skill_dir,
            desired,
            store_dir,
            &mut dir_status,
            messages,
        );
    }
    if dir_status > *status {
        *status = dir_status;
    }
}

fn self_mcp_manifest(env: &AdapterEnv, state: &State) -> Option<serde_json::Value> {
    if state.packages.get(SELF_MCP_PACKAGE)?.kind != PackageKind::Mcp {
        return None;
    }
    store::mcp_manifest(&env.paths.store_dir().join(SELF_MCP_PACKAGE)).ok()
}

/// Remove icedog's own MCP entry from an agent's targets when it matches the
/// managed self package manifest. Used after unbinding the self config, where
/// apply no longer sees a binding and leaves the bare `icedog` key alone.
pub fn remove_self_mcp_entry(env: &AdapterEnv, state: &State, agent: &Agent) -> Result<()> {
    let Some(manifest) = self_mcp_manifest(env, state) else {
        return Ok(());
    };
    let Ok(targets) = target_paths(env, agent) else {
        return Ok(());
    };
    for target in targets {
        let Some(mut doc) = read_mcp_doc(&target.mcp_path)? else {
            continue;
        };
        let Some(servers) = doc
            .get_mut("mcpServers")
            .and_then(|value| value.as_object_mut())
        else {
            continue;
        };
        if servers.get(SELF_MCP_KEY) != Some(&manifest) {
            continue;
        }
        servers.remove(SELF_MCP_KEY);
        let text = serde_json::to_string_pretty(&doc)? + "\n";
        atomic_write(&target.mcp_path, text.as_bytes())?;
    }
    Ok(())
}

fn inspect_mcp_config(
    mcp_path: &Path,
    desired: &Desired,
    self_manifest: Option<&serde_json::Value>,
    status: &mut Status,
    messages: &mut Vec<String>,
) {
    let mut local = Status::Ok;
    match read_mcp_doc(mcp_path) {
        Err(err) => {
            local = Status::Conflict;
            messages.push(err.to_string());
        }
        Ok(doc) => {
            let servers_value = doc.as_ref().and_then(|d| d.get("mcpServers"));
            if servers_value.is_some_and(|value| !value.is_object()) {
                local = Status::Conflict;
                messages.push(format!(
                    "mcpServers must be an object in {}",
                    mcp_path.display()
                ));
            } else {
                let servers = servers_value.and_then(|v| v.as_object());
                for item in &desired.mcps {
                    let existing = servers.and_then(|s| s.get(&item.key));
                    match existing {
                        None => {
                            if local < Status::Missing {
                                local = Status::Missing;
                            }
                            messages.push(format!("缺少 MCP 条目: {}", item.key));
                        }
                        Some(value) if value == &item.entry => {}
                        Some(_) => {
                            if local < Status::Drifted {
                                local = Status::Drifted;
                            }
                            messages.push(format!("MCP 条目与期望不一致: {}", item.key));
                        }
                    }
                }
                if let Some(servers) = servers {
                    let desired_keys: Vec<&str> =
                        desired.mcps.iter().map(|m| m.key.as_str()).collect();
                    for (key, value) in servers {
                        if desired_keys.contains(&key.as_str()) {
                            continue;
                        }
                        let stale = key.starts_with(MCP_KEY_PREFIX)
                            || (key == SELF_MCP_KEY && self_manifest == Some(value));
                        if stale {
                            if local < Status::Drifted {
                                local = Status::Drifted;
                            }
                            messages.push(format!("存在多余的托管 MCP 条目: {key}"));
                        }
                    }
                }
            }
        }
    }
    if local > *status {
        *status = local;
    }
}

pub fn inspect_agent(
    env: &AdapterEnv,
    state: &State,
    agent: &Agent,
) -> (String, Option<String>) {
    if agent.scope == AgentScope::Project
        && agent
            .target
            .as_deref()
            .is_none_or(|target| target.trim().is_empty())
    {
        return (
            "conflict".to_string(),
            Some("project agent is missing target path".to_string()),
        );
    }
    let desired = match desired_for_agent(env, state, agent) {
        Ok(desired) => desired,
        Err(err) => return ("conflict".to_string(), Some(err.to_string())),
    };
    if desired.skills.is_empty() && desired.mcps.is_empty() {
        let message = if agent.configs.is_empty() {
            None
        } else {
            Some("绑定的配置没有启用任何内容".to_string())
        };
        return ("empty".to_string(), message);
    }
    if agent.scope == AgentScope::Project && project_target(agent).is_err() {
        return (
            "missing".to_string(),
            Some(format!(
                "项目目录不存在: {}",
                agent.target.as_deref().unwrap_or_default()
            )),
        );
    }

    let targets = match target_paths(env, agent) {
        Ok(targets) => targets,
        Err(err) => return ("conflict".to_string(), Some(err.to_string())),
    };
    let store_dir = env.paths.store_dir();
    let mut status = Status::Ok;
    let mut messages: Vec<String> = Vec::new();
    let self_manifest = if agent
        .configs
        .iter()
        .any(|name| state.configs.get(name).is_some_and(|config| config.package == SELF_MCP_PACKAGE))
    {
        self_mcp_manifest(env, state)
    } else {
        None
    };

    for target in &targets {
        inspect_skill_entries(target, &desired, &store_dir, &mut status, &mut messages);
        inspect_mcp_config(
            &target.mcp_path,
            &desired,
            self_manifest.as_ref(),
            &mut status,
            &mut messages,
        );
    }

    if status == Status::Ok {
        ("ok".to_string(), None)
    } else {
        let joined = if messages.is_empty() {
            None
        } else {
            Some(messages.join("；"))
        };
        (status.as_str().to_string(), joined)
    }
}

pub fn apply_agent(env: &AdapterEnv, state: &State, agent: &Agent) -> Result<Vec<String>> {
    if agent.scope == AgentScope::Project && project_target(agent).is_err() {
        // Never recreate a project directory the user deleted.
        return Ok(Vec::new());
    }
    let desired = desired_for_agent(env, state, agent)?;
    let store_dir = env.paths.store_dir();
    let targets = target_paths(env, agent)?;

    // Pre-validate conflicts across every target before writing anything.
    let mut mcp_docs = Vec::with_capacity(targets.len());
    for target in &targets {
        for item in &desired.skills {
            let link_path = target.skill_dir.join(&item.name);
            if path_lexists(&link_path) && managed_link_target(&link_path, &store_dir).is_none() {
                return Err(CoreError::msg(format!(
                    "refusing to overwrite unmanaged skill entry: {}",
                    link_path.display()
                )));
            }
        }
        let mcp_doc = read_mcp_doc(&target.mcp_path)?;
        if let Some(doc) = &mcp_doc
            && let Some(servers) = doc.get("mcpServers")
            && !servers.is_object()
        {
            return Err(CoreError::msg(format!(
                "mcpServers must be an object in {}",
                target.mcp_path.display()
            )));
        }
        mcp_docs.push(mcp_doc);
    }

    let mut changed: Vec<String> = Vec::new();
    let mut managed_relative_links: Vec<String> = Vec::new();
    let mut removed_relative_links: Vec<String> = Vec::new();
    let self_manifest = if agent
        .configs
        .iter()
        .any(|name| state.configs.get(name).is_some_and(|config| config.package == SELF_MCP_PACKAGE))
    {
        self_mcp_manifest(env, state)
    } else {
        None
    };

    for (target, mut mcp_doc) in targets.iter().zip(mcp_docs) {
        let skills_dir = &target.skill_dir;
        if !desired.skills.is_empty() || skills_dir.exists() {
            fs::create_dir_all(skills_dir)?;
        }

        for item in &desired.skills {
            let link_path = skills_dir.join(&item.name);
            let expected = fs::canonicalize(&item.version_dir)?;
            let needs_create = match managed_link_target(&link_path, &store_dir) {
                Some(existing) => existing != expected,
                None => true,
            };
            if needs_create {
                if path_lexists(&link_path) {
                    remove_dir_link(&link_path)?;
                }
                create_dir_link(&expected, &link_path)?;
                changed.push(format!("link {}", link_path.display()));
            }
            if let Some(rel) = relative_link_path(agent, &link_path) {
                managed_relative_links.push(rel);
            }
        }

        // Remove stale managed skill links.
        if let Ok(entries) = fs::read_dir(skills_dir) {
            let desired_names: Vec<&str> = desired.skills.iter().map(|s| s.name.as_str()).collect();
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().into_owned();
                if desired_names.contains(&name.as_str()) {
                    continue;
                }
                let path = entry.path();
                if managed_link_target(&path, &store_dir).is_some() {
                    remove_dir_link(&path)?;
                    if let Some(rel) = relative_link_path(agent, &path) {
                        removed_relative_links.push(rel);
                    }
                    changed.push(format!("remove {}", path.display()));
                }
            }
        }

        // Merge MCP managed entries into the native config file.
        let desired_keys: Vec<&str> = desired.mcps.iter().map(|m| m.key.as_str()).collect();
        let mut doc = mcp_doc
            .take()
            .unwrap_or_else(|| serde_json::json!({ "mcpServers": {} }));
        let mut mcp_changed = false;
        {
            let servers = mcp_servers_map(&mut doc, &target.mcp_path)?;
            let extra_keys: Vec<String> = servers
                .keys()
                .filter(|key| {
                    !desired_keys.contains(&key.as_str())
                        && (key.starts_with(MCP_KEY_PREFIX)
                            || (key.as_str() == SELF_MCP_KEY
                                && servers
                                    .get(key.as_str())
                                    .is_some_and(|value| self_manifest.as_ref() == Some(value))))
                })
                .cloned()
                .collect();
            for key in extra_keys {
                servers.remove(&key);
                mcp_changed = true;
                changed.push(format!("remove mcp {key}"));
            }
            for item in &desired.mcps {
                if servers.get(&item.key) != Some(&item.entry) {
                    servers.insert(item.key.clone(), item.entry.clone());
                    mcp_changed = true;
                    changed.push(format!("mcp {}", item.key));
                }
            }
        }
        // Only touch the user's MCP config file when a managed entry actually changed.
        if mcp_changed {
            let text = serde_json::to_string_pretty(&doc)? + "\n";
            atomic_write(&target.mcp_path, text.as_bytes())?;
        }
    }

    if (!managed_relative_links.is_empty() || !removed_relative_links.is_empty())
        && let Some(project) = agent.target.as_deref()
    {
        let _ = update_project_exclude(
            Path::new(project),
            &managed_relative_links,
            &removed_relative_links,
        );
    }

    Ok(changed)
}

fn relative_link_path(agent: &Agent, link_path: &Path) -> Option<String> {
    if agent.scope != AgentScope::Project {
        return None;
    }
    let project_root = Path::new(agent.target.as_deref()?);
    let rel = link_path.strip_prefix(project_root).ok()?;
    let rel_str = rel.to_string_lossy().replace('\\', "/");
    Some(format!("/{rel_str}"))
}

fn update_project_exclude(
    project_root: &Path,
    add_paths: &[String],
    remove_paths: &[String],
) -> Result<()> {
    let git_dir = project_root.join(".git");
    if !git_dir.is_dir() {
        return Ok(());
    }
    let info_dir = git_dir.join("info");
    fs::create_dir_all(&info_dir)?;
    let exclude = info_dir.join("exclude");
    let original = fs::read_to_string(&exclude).unwrap_or_default();
    let original_count = original.lines().count();
    let mut lines: Vec<String> = original
        .lines()
        .filter(|line| !remove_paths.iter().any(|path| line.trim() == path))
        .map(str::to_string)
        .collect();
    let mut changed = lines.len() != original_count;
    for path in add_paths {
        if !lines.iter().any(|line| line.trim() == path) {
            lines.push(path.clone());
            changed = true;
        }
    }
    if changed {
        let mut text = lines.join("\n");
        if !text.is_empty() {
            text.push('\n');
        }
        fs::write(exclude, text)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn junction_roundtrip() {
        let tmp = tempfile::tempdir().unwrap();
        let target = tmp.path().join("target");
        fs::create_dir_all(&target).unwrap();
        fs::write(target.join("SKILL.md"), "x").unwrap();
        let link = tmp.path().join("link");
        create_dir_link(&target, &link).unwrap();
        #[cfg(windows)]
        assert!(junction::exists(&link).unwrap());
        assert_eq!(
            managed_link_target(&link, tmp.path()),
            Some(fs::canonicalize(&target).unwrap())
        );
        remove_dir_link(&link).unwrap();
        assert!(!link.exists());
    }

    #[test]
    fn unmanaged_directory_is_not_managed() {
        let tmp = tempfile::tempdir().unwrap();
        let target = tmp.path().join("target");
        let store = tmp.path().join("store");
        fs::create_dir_all(&target).unwrap();
        fs::create_dir_all(&store).unwrap();
        assert_eq!(managed_link_target(&target, &store), None);
    }
}
