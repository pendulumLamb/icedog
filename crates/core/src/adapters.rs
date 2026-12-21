use crate::error::{CoreError, Result};
use crate::model::{Agent, AgentScope, PackageKind, State};
use crate::state::{atomic_write, IcedogPaths};
use crate::store;
use std::fs;
use std::path::{Path, PathBuf};

pub const CLIENT_KIMI: &str = "kimi-code";
pub const CLIENT_CLAUDE: &str = "claude-code";
pub const MCP_KEY_PREFIX: &str = "icedog-";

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

pub fn skill_dir(env: &AdapterEnv, agent: &Agent) -> Result<PathBuf> {
    validate_client(&agent.client)?;
    match (agent.client.as_str(), agent.scope) {
        (CLIENT_KIMI, AgentScope::Global) => Ok(env.kimi_root().join("skills")),
        (CLIENT_KIMI, AgentScope::Project) => {
            Ok(project_target(agent)?.join(".kimi-code").join("skills"))
        }
        (CLIENT_CLAUDE, AgentScope::Global) => Ok(env.home.join(".claude").join("skills")),
        (CLIENT_CLAUDE, AgentScope::Project) => {
            Ok(project_target(agent)?.join(".claude").join("skills"))
        }
        _ => unreachable!(),
    }
}

pub fn mcp_config_path(env: &AdapterEnv, agent: &Agent) -> Result<PathBuf> {
    validate_client(&agent.client)?;
    match (agent.client.as_str(), agent.scope) {
        (CLIENT_KIMI, AgentScope::Global) => Ok(env.kimi_root().join("mcp.json")),
        (CLIENT_KIMI, AgentScope::Project) => {
            Ok(project_target(agent)?.join(".kimi-code").join("mcp.json"))
        }
        (CLIENT_CLAUDE, AgentScope::Global) => Ok(env.home.join(".claude.json")),
        (CLIENT_CLAUDE, AgentScope::Project) => {
            Ok(project_target(agent)?.join(".mcp.json"))
        }
        _ => unreachable!(),
    }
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
    for config_name in &agent.configs {
        let config = state
            .configs
            .get(config_name)
            .ok_or_else(|| CoreError::msg(format!("config not found: {config_name}")))?;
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
                    key: format!("{MCP_KEY_PREFIX}{}", config.package),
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
            Some(format!(
                "链接指向了其他版本: {}",
                link_path.display()
            )),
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

pub fn inspect_agent(
    env: &AdapterEnv,
    state: &State,
    agent: &Agent,
) -> (String, Option<String>) {
    if agent.scope == AgentScope::Project
        && let Err(err) = project_target(agent)
    {
        return ("conflict".to_string(), Some(err.to_string()));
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

    let store_dir = env.paths.store_dir();
    let mut status = Status::Ok;
    let mut messages: Vec<String> = Vec::new();

    let skills_dir = match skill_dir(env, agent) {
        Ok(path) => Some(path),
        Err(err) => return ("conflict".to_string(), Some(err.to_string())),
    };
    if let Some(skills_dir) = &skills_dir {
        for item in &desired.skills {
            let link_path = skills_dir.join(&item.name);
            let (item_status, message) =
                inspect_skill_link(&link_path, &item.version_dir, &store_dir);
            if item_status > status {
                status = item_status;
            }
            if let Some(message) = message {
                messages.push(message);
            }
        }
        if status < Status::Conflict {
            let desired_names: Vec<&str> = desired.skills.iter().map(|s| s.name.as_str()).collect();
            if let Ok(entries) = fs::read_dir(skills_dir) {
                for entry in entries.flatten() {
                    let name = entry.file_name().to_string_lossy().into_owned();
                    if desired_names.contains(&name.as_str()) {
                        continue;
                    }
                    let path = entry.path();
                    if managed_link_target(&path, &store_dir).is_some() {
                        if status < Status::Drifted {
                            status = Status::Drifted;
                        }
                        messages.push(format!("存在多余的托管 skill 链接: {path:?}"));
                    }
                }
            }
        }
    }

    let mcp_path = match mcp_config_path(env, agent) {
        Ok(path) => Some(path),
        Err(err) => return ("conflict".to_string(), Some(err.to_string())),
    };
    if let Some(mcp_path) = &mcp_path {
        match read_mcp_doc(mcp_path) {
            Err(err) => {
                status = Status::Conflict;
                messages.push(err.to_string());
            }
            Ok(doc) => {
                let servers_value = doc.as_ref().and_then(|d| d.get("mcpServers"));
                if servers_value.is_some_and(|value| !value.is_object()) {
                    status = Status::Conflict;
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
                                if status < Status::Missing {
                                    status = Status::Missing;
                                }
                                messages.push(format!("缺少 MCP 条目: {}", item.key));
                            }
                            Some(value) if value == &item.entry => {}
                            Some(_) => {
                                if status < Status::Drifted {
                                    status = Status::Drifted;
                                }
                                messages.push(format!("MCP 条目与期望不一致: {}", item.key));
                            }
                        }
                    }
                    if let Some(servers) = servers {
                        let desired_keys: Vec<&str> =
                            desired.mcps.iter().map(|m| m.key.as_str()).collect();
                        for key in servers.keys() {
                            if key.starts_with(MCP_KEY_PREFIX)
                                && !desired_keys.contains(&key.as_str())
                            {
                                if status < Status::Drifted {
                                    status = Status::Drifted;
                                }
                                messages.push(format!("存在多余的托管 MCP 条目: {key}"));
                            }
                        }
                    }
                }
            }
        }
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
    let desired = desired_for_agent(env, state, agent)?;
    let store_dir = env.paths.store_dir();
    let skills_dir = skill_dir(env, agent)?;
    let mcp_path = mcp_config_path(env, agent)?;

    // Pre-validate conflicts before writing anything.
    for item in &desired.skills {
        let link_path = skills_dir.join(&item.name);
        if path_lexists(&link_path) && managed_link_target(&link_path, &store_dir).is_none() {
            return Err(CoreError::msg(format!(
                "refusing to overwrite unmanaged skill entry: {}",
                link_path.display()
            )));
        }
    }
    let mut mcp_doc = read_mcp_doc(&mcp_path)?;
    if let Some(doc) = &mcp_doc
        && let Some(servers) = doc.get("mcpServers")
        && !servers.is_object()
    {
        return Err(CoreError::msg(format!(
            "mcpServers must be an object in {}",
            mcp_path.display()
        )));
    }

    let mut changed: Vec<String> = Vec::new();
    let mut managed_relative_links: Vec<String> = Vec::new();
    let mut removed_relative_links: Vec<String> = Vec::new();

    if !desired.skills.is_empty() || skills_dir.exists() {
        fs::create_dir_all(&skills_dir)?;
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
    if let Ok(entries) = fs::read_dir(&skills_dir) {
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

    // Merge MCP managed entries.
    let desired_keys: Vec<&str> = desired.mcps.iter().map(|m| m.key.as_str()).collect();
    let mut doc = mcp_doc
        .take()
        .unwrap_or_else(|| serde_json::json!({ "mcpServers": {} }));
    let mut mcp_changed = false;
    {
        let servers = mcp_servers_map(&mut doc, &mcp_path)?;
        let extra_keys: Vec<String> = servers
            .keys()
            .filter(|key| key.starts_with(MCP_KEY_PREFIX) && !desired_keys.contains(&key.as_str()))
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
        atomic_write(&mcp_path, text.as_bytes())?;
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
