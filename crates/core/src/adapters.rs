use crate::error::{CoreError, Result};
use crate::mcp_config::{self, EntryStyle, FileKind, NativeMcp};
use crate::model::{Agent, AgentScope, PackageKind, State};
use crate::state::IcydogPaths;
use crate::store;
use std::fs;
use std::path::{Path, PathBuf};

pub const CLIENT_KIMI: &str = "kimi-code";
pub const CLIENT_CLAUDE: &str = "claude-code";
pub const CLIENT_CODEX: &str = "codex";
/// Recovery key only, never a separate Agent.
pub(crate) const CODEX_SHARED: &str = "codex-shared";

fn shared_skills(env: &AdapterEnv) -> PathBuf {
    env.home.join(".agents").join("skills")
}

pub(crate) fn skill_origin<'a>(env: &AdapterEnv, client: &'a str, path: &Path) -> &'a str {
    if client == CLIENT_CODEX && path.parent() == Some(shared_skills(env).as_path()) {
        CODEX_SHARED
    } else {
        client
    }
}
pub const CLIENT_GEMINI: &str = "gemini-cli";
pub const CLIENT_GROK: &str = "grok-build";
pub const CLIENT_OPENCODE: &str = "opencode";
pub const CLIENT_HERMES: &str = "hermes";
pub const CLIENT_PI: &str = "pi";
pub const CLIENT_MINIMAX: &str = "minimax-code";
pub const CLIENT_DSH: &str = "deepseek-harness";
pub const CLIENT_ANTIGRAVITY: &str = "antigravity";
pub const CLIENT_OMP: &str = "oh-my-pi";
pub const CLIENT_ZCODE: &str = "zcode";
/// Client of project-scoped agents: applies to every supported client.
pub const CLIENT_ALL: &str = "*";
pub const MCP_KEY_PREFIX: &str = "icydog-";
/// Package name and MCP key of icydog's own server entry (`icydog mcp`).
pub const SELF_MCP_PACKAGE: &str = "icydog";
pub const SELF_MCP_KEY: &str = "icydog";

/// Managed MCP key for a package: icydog's own package uses the bare
/// `icydog` key so agents see it as `icydog`, every other package uses the
/// `icydog-<package>` namespace.
pub fn mcp_key_for(package: &str) -> String {
    if package == SELF_MCP_PACKAGE {
        SELF_MCP_KEY.to_string()
    } else {
        format!("{MCP_KEY_PREFIX}{package}")
    }
}

/// DSH has independent native profiles. An original belongs only to the
/// profiles that actually contained it when refresh ran.
pub(crate) fn mcp_origin_key(client: &str, native: &NativeMcp) -> String {
    if native.kind == FileKind::DshProfile
        && let Some(profile) = native.path.parent().and_then(Path::file_name)
    {
        return format!("{client}:{}", profile.to_string_lossy());
    }
    client.to_owned()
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
    pub paths: IcydogPaths,
    pub sandbox: Option<PathBuf>,
}

impl AdapterEnv {
    pub fn current() -> Self {
        let real_home = dirs::home_dir().unwrap_or_else(|| PathBuf::from("."));
        let state_dir = crate::state_dir();
        let paths = IcydogPaths::new(state_dir);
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
        let paths = IcydogPaths::new(root.join("icydog"));
        let real_home = root.join("real-home");
        let home = root.join("home");
        let _ = fs::create_dir_all(&real_home);
        let _ = fs::create_dir_all(&home);
        Self {
            real_home,
            sandbox: Some(home.clone()),
            home,
            paths,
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

const CLIENTS: &[&str] = &[
    CLIENT_KIMI,
    CLIENT_CLAUDE,
    CLIENT_CODEX,
    CLIENT_GEMINI,
    CLIENT_GROK,
    CLIENT_OPENCODE,
    CLIENT_HERMES,
    CLIENT_PI,
    CLIENT_MINIMAX,
    CLIENT_DSH,
    CLIENT_ANTIGRAVITY,
    CLIENT_OMP,
    CLIENT_ZCODE,
];

/// Clients with project-level skill/MCP conventions; project agents only write
/// to these.
const PROJECT_CLIENTS: &[&str] = &[CLIENT_KIMI, CLIENT_CLAUDE, CLIENT_CODEX];

pub fn supported_clients() -> &'static [&'static str] {
    CLIENTS
}

pub fn project_clients() -> &'static [&'static str] {
    PROJECT_CLIENTS
}

pub fn is_supported_client(client: &str) -> bool {
    supported_clients().contains(&client)
}

pub fn client_label(client: &str) -> &str {
    match client {
        CLIENT_KIMI => "Kimi Code",
        CLIENT_CLAUDE => "Claude Code",
        CLIENT_CODEX => "Codex",
        CLIENT_GEMINI => "Gemini CLI",
        CLIENT_GROK => "Grok Build",
        CLIENT_OPENCODE => "OpenCode",
        CLIENT_HERMES => "Hermes Agent",
        CLIENT_PI => "Pi",
        CLIENT_MINIMAX => "MiniMax Code",
        CLIENT_DSH => "DeepSeek Harness",
        CLIENT_ANTIGRAVITY => "Antigravity",
        CLIENT_OMP => "Oh My Pi",
        CLIENT_ZCODE => "ZCode",
        CLIENT_ALL => "项目",
        _ => client,
    }
}

/// 客户端支持的环境变量覆盖目录；沙箱模式返回 None，确保 debug 构建不跟随真实环境变量。
fn env_dir(env: &AdapterEnv, vars: &[&str]) -> Option<PathBuf> {
    if env.sandbox.is_some() {
        return None;
    }
    vars.iter().find_map(|var| {
        std::env::var_os(var)
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
    })
}

fn hermes_platform_dir(home: &Path) -> PathBuf {
    #[cfg(windows)]
    {
        home.join("AppData").join("Local").join("hermes")
    }
    #[cfg(not(windows))]
    {
        home.join(".hermes")
    }
}

fn hermes_root(env: &AdapterEnv) -> PathBuf {
    if let Some(dir) = env_dir(env, &["HERMES_HOME"]) {
        return dir;
    }
    #[cfg(windows)]
    {
        let platform = hermes_platform_dir(&env.real_home);
        if !platform.exists() && env.real_home.join(".hermes").exists() {
            return env.home.join(".hermes");
        }
    }
    hermes_platform_dir(&env.home)
}

pub(crate) fn client_root(env: &AdapterEnv, client: &str) -> Result<PathBuf> {
    Ok(match client {
        CLIENT_CLAUDE => env.home.join(".claude"),
        CLIENT_KIMI => env.kimi_root(),
        CLIENT_CODEX => env_dir(env, &["CODEX_HOME"]).unwrap_or_else(|| env.home.join(".codex")),
        CLIENT_GEMINI => env.home.join(".gemini"),
        CLIENT_GROK => env.home.join(".grok"),
        CLIENT_OPENCODE => env.home.join(".config").join("opencode"),
        CLIENT_HERMES => hermes_root(env),
        CLIENT_PI => env_dir(env, &["PI_CODING_AGENT_DIR"])
            .unwrap_or_else(|| env.home.join(".pi").join("agent")),
        CLIENT_MINIMAX => env_dir(env, &["MINIMAX_DATA_DIR", "MAVIS_DATA_DIR"])
            .unwrap_or_else(|| env.home.join(".minimax")),
        CLIENT_DSH => env_dir(env, &["DSH_HOME"]).unwrap_or_else(|| env.home.join(".dsh")),
        CLIENT_ANTIGRAVITY => env.home.join(".gemini").join("config"),
        CLIENT_OMP => env.home.join(".omp").join("agent"),
        CLIENT_ZCODE => env.home.join(".zcode"),
        other => return Err(CoreError::msg(format!("unsupported client: {other}"))),
    })
}

/// Whether a client directory holds anything besides `skills/` trees.
///
/// External skill installers create `<client>/skills/` (or nested config
/// folders that only contain `skills/`) even when the agent itself is not
/// installed, so a directory with nothing but skills does not count as a
/// detected agent. An empty root still counts, matching the plain
/// "config dir exists" heuristic for freshly initialized clients.
fn has_client_data(dir: &Path, allow_empty: bool) -> bool {
    let Ok(entries) = fs::read_dir(dir) else {
        return false;
    };
    let entries: Vec<_> = entries.flatten().collect();
    if entries.is_empty() {
        return allow_empty;
    }
    entries.iter().any(|entry| {
        if entry.file_name() == "skills" {
            return false;
        }
        let path = entry.path();
        if is_link_entry(&path) {
            return true;
        }
        if path.is_dir() {
            return has_client_data(&path, false);
        }
        true
    })
}

fn client_dir_detected(dir: &Path) -> bool {
    dir.is_dir() && has_client_data(dir, true)
}

fn detect_global_client(env: &AdapterEnv, client: &str) -> bool {
    let real = &env.real_home;
    // 探测始终看真实环境（沙箱下 env_dir 返回 None），但非沙箱时与写入目录一致地尊重环境变量覆盖。
    let detect_root = |vars: &[&str], default: PathBuf| env_dir(env, vars).unwrap_or(default);
    match client {
        CLIENT_CLAUDE => {
            client_dir_detected(&real.join(".claude")) || real.join(".claude.json").exists()
        }
        CLIENT_KIMI => {
            client_dir_detected(&detect_root(&["KIMI_CODE_HOME"], real.join(".kimi-code")))
        }
        CLIENT_CODEX => client_dir_detected(&codex_user_dir(env)),
        CLIENT_GEMINI => client_dir_detected(&real.join(".gemini")),
        CLIENT_GROK => client_dir_detected(&real.join(".grok")),
        CLIENT_OPENCODE => client_dir_detected(&real.join(".config").join("opencode")),
        CLIENT_HERMES => match env_dir(env, &["HERMES_HOME"]) {
            Some(dir) => client_dir_detected(&dir),
            None => {
                client_dir_detected(&real.join(".hermes"))
                    || client_dir_detected(&hermes_platform_dir(real))
            }
        },
        CLIENT_PI => client_dir_detected(&detect_root(
            &["PI_CODING_AGENT_DIR"],
            real.join(".pi").join("agent"),
        )),
        CLIENT_MINIMAX => client_dir_detected(&detect_root(
            &["MINIMAX_DATA_DIR", "MAVIS_DATA_DIR"],
            real.join(".minimax"),
        )),
        CLIENT_DSH => client_dir_detected(&detect_root(&["DSH_HOME"], real.join(".dsh"))),
        CLIENT_ANTIGRAVITY => {
            client_dir_detected(&real.join(".gemini").join("antigravity-cli"))
                || client_dir_detected(&real.join(".gemini").join("antigravity"))
                || client_dir_detected(&real.join(".gemini").join("config"))
        }
        CLIENT_OMP => client_dir_detected(&real.join(".omp").join("agent")),
        CLIENT_ZCODE => client_dir_detected(&real.join(".zcode")),
        _ => false,
    }
}

pub fn detect_global_clients(env: &AdapterEnv) -> Vec<&'static str> {
    supported_clients()
        .iter()
        .copied()
        .filter(|client| detect_global_client(env, client))
        .collect()
}

pub(crate) fn global_agent(client: &str) -> Agent {
    Agent {
        client: client.to_string(),
        scope: AgentScope::Global,
        target: None,
        configs: Vec::new(),
    }
}

fn is_link_entry(path: &Path) -> bool {
    // Rust 把 junction 也报告为 symlink。不要用 `junction::exists`：它以 share_mode(0)
    // 打开目录，并发检查时会失败，把托管链接误判成普通目录。
    fs::symlink_metadata(path)
        .map(|meta| meta.file_type().is_symlink())
        .unwrap_or(false)
}

/// Existing skill directories under the client's global skill dir that icydog
/// does not manage yet (real directories only; links are left alone).
pub fn unmanaged_global_skills(env: &AdapterEnv, client: &str) -> Result<Vec<(String, PathBuf)>> {
    let agent = global_agent(client);
    let dir = skill_dir_for(env, &agent, client)?;
    let mut out = Vec::new();
    read_unmanaged_skills(&dir, None, &mut out)?;
    if client == CLIENT_CODEX {
        let shared = shared_skills(env);
        // Never take ownership through a redirected shared directory. Either
        // location can also contain a manual link or a same-named user skill.
        if !shared.is_symlink() && !env.home.join(".agents").is_symlink() {
            out.retain(|(name, _)| !path_lexists(&shared.join(name)));
            read_unmanaged_skills(&shared, Some(&dir), &mut out)?;
        }
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(out)
}

fn read_unmanaged_skills(
    dir: &Path,
    other: Option<&Path>,
    out: &mut Vec<(String, PathBuf)>,
) -> Result<()> {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(err) => return Err(err.into()),
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') {
            continue;
        }
        let path = entry.path();
        if is_link_entry(&path) || other.is_some_and(|root| path_lexists(&root.join(&name))) {
            continue;
        }
        if path.is_dir() && store::is_skill_dir(&path) {
            out.push((name, path));
        }
    }
    Ok(())
}

/// MCP servers already configured in the client's global MCP file that icydog
/// does not manage (keys without the `icydog-` prefix, excluding icydog's own
/// `icydog` entry).
pub fn unmanaged_global_mcps(
    env: &AdapterEnv,
    client: &str,
) -> Result<Vec<(String, serde_json::Value)>> {
    let target = global_mcp_target(env, client)?;
    let Some(entries) = mcp_config::read_entries(&target)? else {
        return Ok(Vec::new());
    };
    Ok(entries
        .iter()
        .filter(|(key, entry)| {
            !key.starts_with(MCP_KEY_PREFIX)
                && !matches!(key.as_str(), SELF_MCP_KEY | crate::legacy::OLD)
                && !crate::codex_repl::bundled(client, key, entry)
        })
        .map(|(key, value)| (key.clone(), mcp_config::parse_entry(target.style, value)))
        .collect())
}

/// The launcher selects the binding, never a tools/call argument. Project
/// registrations retain their local scope and cannot run a global scan.
pub(crate) fn scoped_self(mut entry: serde_json::Value, client: &str) -> serde_json::Value {
    if entry["args"] == serde_json::json!(["mcp"]) {
        entry["args"] = serde_json::json!(["mcp", "--agent", client]);
    }
    entry
}

fn for_agent(entry: serde_json::Value, agent: &Agent) -> serde_json::Value {
    if agent.scope == AgentScope::Global {
        scoped_self(entry, &agent.client)
    } else {
        entry
    }
}

fn matches_self_mcp(
    client: &str,
    style: EntryStyle,
    existing: &serde_json::Value,
    command: &Path,
) -> bool {
    let manifest = scoped_self(
        serde_json::json!({"command": store::path_string(command), "args": ["mcp"]}),
        client,
    );
    mcp_config::render_entry(style, SELF_MCP_KEY, &manifest).as_ref().ok() == Some(existing)
}

pub(crate) fn self_mcp_for_client(env: &AdapterEnv, client: &str, command: &Path) -> SelfMcpStatus {
    let mut status = SelfMcpStatus {
        client: client.to_string(),
        client_label: client_label(client).to_string(),
        path: String::new(),
        state: "error".to_string(),
        message: None,
    };
    let target = match global_mcp_target(env, client) {
        Ok(target) => target,
        Err(err) => {
            status.message = Some(err.to_string());
            return status;
        }
    };
    status.path = store::path_string(&target.path);
    let entries = match mcp_config::read_entries(&target) {
        Ok(entries) => entries.unwrap_or_default(),
        Err(err) => {
            status.state = "conflict".to_string();
            status.message = Some(err.to_string());
            return status;
        }
    };
    match entries.get(SELF_MCP_KEY) {
        Some(entry) if matches_self_mcp(client, target.style, entry, command) => {
            status.state = "ok".to_string();
        }
        Some(entry) => {
            status.state = "conflict".to_string();
            let manifest = mcp_config::parse_entry(target.style, entry);
            status.message = Some(format!(
                "command: {}",
                manifest.get("command").and_then(|value| value.as_str()).unwrap_or("?")
            ));
        }
        None => {
            status.state = "missing".to_string();
        }
    }
    status
}

/// Whether each detected global agent already has icydog's own MCP entry
/// pointing at `command` (`ok` / `missing` / `conflict` / `error`). Read-only.
pub fn self_mcp_status(env: &AdapterEnv, command: &Path) -> Vec<SelfMcpStatus> {
    detect_global_clients(env)
        .into_iter()
        .map(|client| self_mcp_for_client(env, client, command))
        .collect()
}

pub fn global_mcp_config_path(env: &AdapterEnv, client: &str) -> Result<PathBuf> {
    Ok(global_mcp_target(env, client)?.path)
}

/// Remove a non-managed MCP entry from the client's global MCP file so the
/// adopted entry can be rewritten under its `icydog-` key.
pub fn remove_global_mcp_entry(env: &AdapterEnv, client: &str, key: &str) -> Result<()> {
    let target = global_mcp_target(env, client)?;
    let Some(old) = mcp_config::read_entries(&target)? else {
        return Ok(());
    };
    if !old.contains_key(key) {
        return Ok(());
    }
    let mut new = old.clone();
    new.remove(key);
    mcp_config::write_entries(&target, Some(&old), &new)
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
        AgentScope::Global => client_root(env, &agent.client),
    }
}

/// Clients an agent writes to: a project agent with the wildcard client
/// targets every client that has project-level conventions.
fn agent_clients(agent: &Agent) -> Result<Vec<&'static str>> {
    if agent.client == CLIENT_ALL {
        if agent.scope == AgentScope::Project {
            return Ok(project_clients().to_vec());
        }
        return Err(CoreError::msg(format!("unsupported client: {}", agent.client)));
    }
    validate_client(&agent.client)?;
    Ok(supported_clients()
        .iter()
        .copied()
        .filter(|client| *client == agent.client)
        .collect())
}

fn skill_dir_for(env: &AdapterEnv, agent: &Agent, client: &str) -> Result<PathBuf> {
    match (client, agent.scope) {
        (CLIENT_KIMI, AgentScope::Project) => {
            Ok(project_target(agent)?.join(".kimi-code").join("skills"))
        }
        (CLIENT_CLAUDE, AgentScope::Project) => {
            Ok(project_target(agent)?.join(".claude").join("skills"))
        }
        (CLIENT_CODEX, AgentScope::Project) => {
            Ok(project_target(agent)?.join(".agents").join("skills"))
        }
        (_, AgentScope::Project) => Err(CoreError::msg(format!("unsupported client: {client}"))),
        (_, AgentScope::Global) => Ok(client_root(env, client)?.join("skills")),
    }
}

fn json_mcp_target(path: PathBuf, style: EntryStyle) -> NativeMcp {
    NativeMcp {
        path,
        kind: FileKind::JsonMcpServers,
        style,
    }
}

pub(crate) fn global_mcp_target(env: &AdapterEnv, client: &str) -> Result<NativeMcp> {
    let root = client_root(env, client)?;
    Ok(match client {
        CLIENT_CLAUDE => json_mcp_target(env.home.join(".claude.json"), EntryStyle::Raw),
        CLIENT_KIMI => json_mcp_target(root.join("mcp.json"), EntryStyle::Raw),
        CLIENT_CODEX => NativeMcp {
            path: root.join("config.toml"),
            kind: FileKind::TomlMcpServers,
            style: EntryStyle::Codex,
        },
        CLIENT_GEMINI => json_mcp_target(root.join("settings.json"), EntryStyle::Gemini),
        CLIENT_GROK => NativeMcp {
            path: root.join("config.toml"),
            kind: FileKind::TomlMcpServers,
            style: EntryStyle::Grok,
        },
        CLIENT_OPENCODE => {
            let jsonc = root.join("opencode.jsonc");
            let path = if jsonc.exists() {
                jsonc
            } else {
                root.join("opencode.json")
            };
            NativeMcp {
                path,
                kind: FileKind::OpenCodeJson,
                style: EntryStyle::OpenCode,
            }
        }
        CLIENT_HERMES => NativeMcp {
            path: root.join("config.yaml"),
            kind: FileKind::HermesYaml,
            style: EntryStyle::Hermes,
        },
        CLIENT_PI => json_mcp_target(root.join("mcp.json"), EntryStyle::Pi),
        CLIENT_MINIMAX => json_mcp_target(root.join("mcp.json"), EntryStyle::TypedEnabled),
        CLIENT_DSH => NativeMcp {
            path: root.join("profiles").join("web").join("cordis.patch.yml"),
            kind: FileKind::DshProfiles,
            style: EntryStyle::Dsh,
        },
        CLIENT_ANTIGRAVITY => {
            json_mcp_target(root.join("mcp_config.json"), EntryStyle::Antigravity)
        }
        CLIENT_OMP => json_mcp_target(root.join("mcp.json"), EntryStyle::TypedEnabled),
        CLIENT_ZCODE => NativeMcp {
            path: root.join("cli").join("config.json"),
            kind: FileKind::ZCodeJson,
            style: EntryStyle::TypedEnabled,
        },
        other => return Err(CoreError::msg(format!("unsupported client: {other}"))),
    })
}

fn mcp_target_for(env: &AdapterEnv, agent: &Agent, client: &str) -> Result<NativeMcp> {
    match agent.scope {
        AgentScope::Global => global_mcp_target(env, client),
        AgentScope::Project => match client {
            CLIENT_KIMI => Ok(json_mcp_target(
                project_target(agent)?.join(".kimi-code").join("mcp.json"),
                EntryStyle::Raw,
            )),
            CLIENT_CLAUDE => Ok(json_mcp_target(
                project_target(agent)?.join(".mcp.json"),
                EntryStyle::Raw,
            )),
            CLIENT_CODEX => Ok(NativeMcp {
                path: project_target(agent)?.join(".codex").join("config.toml"),
                kind: FileKind::TomlMcpServers,
                style: EntryStyle::Codex,
            }),
            _ => Err(CoreError::msg(format!("unsupported client: {client}"))),
        },
    }
}

pub(crate) struct TargetPaths {
    pub(crate) client: &'static str,
    pub(crate) skill_dir: PathBuf,
    pub(crate) shared_dir: Option<PathBuf>,
    pub(crate) mcp: NativeMcp,
    /// Wildcard project targets only write to clients that actually opened the
    /// project; inactive targets only clean leftover managed artifacts.
    active: bool,
}

impl TargetPaths {
    fn skill_root(&self, item: &DesiredSkill) -> &Path {
        match &self.shared_dir {
            Some(dir) if item.shared => dir,
            _ => &self.skill_dir,
        }
    }

    pub(crate) fn managed_shared_dir(&self, state: &State) -> Result<Option<&Path>> {
        let Some(dir) = self.shared_dir.as_deref() else { return Ok(None) };
        if !state.adopted_skills.contains_key(CODEX_SHARED) {
            return Ok(None);
        }
        if dir.is_symlink() || dir.parent().is_some_and(Path::is_symlink) {
            return Err(CoreError::msg(format!(
                "refusing to overwrite unmanaged skill entry: {}", dir.display()
            )));
        }
        Ok(Some(dir))
    }

    fn skill_dirs(&self, state: &State) -> Result<impl Iterator<Item = &Path>> {
        Ok(std::iter::once(self.skill_dir.as_path()).chain(self.managed_shared_dir(state)?))
    }
}

fn normalize_path(raw: &str) -> String {
    let trimmed = raw.trim().trim_matches('"');
    let stripped = store::path_string(Path::new(trimmed));
    let slashed = stripped.replace('\\', "/");
    let trimmed_end = slashed.trim_end_matches('/');
    if cfg!(windows) {
        trimmed_end.to_lowercase()
    } else {
        trimmed_end.to_string()
    }
}

// A broken registry is not evidence that the client stopped using a project.
// Never include the contents of a user's configuration in parse errors.
fn read_registry(path: &Path) -> Result<Option<String>> {
    match fs::read_to_string(path) {
        Ok(text) => Ok(Some(text)),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(err) => Err(CoreError::msg(format!(
            "无法读取 {}: {err}",
            path.display()
        ))),
    }
}

fn invalid_registry(path: &Path) -> CoreError {
    CoreError::msg(format!("无法解析项目记录 {}", path.display()))
}

fn json_projects(path: &Path) -> Result<serde_json::Map<String, serde_json::Value>> {
    let Some(text) = read_registry(path)? else {
        return Ok(Default::default());
    };
    let mut doc: serde_json::Map<String, serde_json::Value> =
        serde_json::from_str(text.trim_start_matches('\u{feff}'))
            .map_err(|_| invalid_registry(path))?;
    match doc.remove("projects") {
        Some(serde_json::Value::Object(projects)) => Ok(projects),
        None => Ok(Default::default()),
        _ => Err(invalid_registry(path)),
    }
}

fn same_project(raw: &str, project_key: &str) -> bool {
    let normalized = normalize_path(raw);
    if normalized == project_key {
        return true;
    }
    // The picker resolves junctions and symlinks. A registry may still have
    // the original path. Never probe unrelated UNC paths from client history.
    let path = Path::new(raw);
    path.is_absolute()
        && !normalized.starts_with("//")
        && fs::canonicalize(path)
            .is_ok_and(|dir| normalize_path(&store::path_string(&dir)) == project_key)
}

fn kimi_uses_project(env: &AdapterEnv, project_key: &str) -> Result<bool> {
    let root =
        env_dir(env, &["KIMI_CODE_HOME"]).unwrap_or_else(|| env.real_home.join(".kimi-code"));
    let matches = |path: &str| same_project(path, project_key);
    for project in json_projects(&root.join("projects.json"))?.values() {
        if project
            .get("root")
            .and_then(|v| v.as_str())
            .is_some_and(matches)
            || project
                .get("additional_dirs")
                .and_then(|v| v.as_array())
                .is_some_and(|dirs| dirs.iter().filter_map(|v| v.as_str()).any(matches))
        {
            return Ok(true);
        }
    }
    let index = root.join("session_index.jsonl");
    let Some(text) = read_registry(&index)? else {
        return Ok(false);
    };
    let mut malformed = false;
    for line in text
        .trim_start_matches('\u{feff}')
        .lines()
        .filter(|line| !line.trim().is_empty())
    {
        let Ok(entry) = serde_json::from_str::<serde_json::Value>(line) else {
            malformed = true;
            continue;
        };
        if entry
            .get("workDir")
            .or_else(|| entry.get("work_dir"))
            .and_then(|v| v.as_str())
            .is_some_and(matches)
        {
            return Ok(true);
        }
    }
    if malformed {
        return Err(invalid_registry(&index));
    }
    Ok(false)
}

fn codex_user_dir(env: &AdapterEnv) -> PathBuf {
    env_dir(env, &["CODEX_HOME"]).unwrap_or_else(|| env.real_home.join(".codex"))
}

fn codex_trusts_project(env: &AdapterEnv, project_key: &str) -> Result<bool> {
    let path = codex_user_dir(env).join("config.toml");
    let Some(text) = read_registry(&path)? else {
        return Ok(false);
    };
    let doc: toml::Table =
        toml::from_str(text.trim_start_matches('\u{feff}')).map_err(|_| invalid_registry(&path))?;
    let Some(projects) = doc.get("projects") else {
        return Ok(false);
    };
    let mut trusted = false;
    for (dir, project) in projects.as_table().ok_or_else(|| invalid_registry(&path))? {
        if same_project(dir, project_key) {
            // An explicit denial wins over another spelling of the same path.
            let record = project.as_table().ok_or_else(|| invalid_registry(&path))?;
            match record.get("trust_level") {
                Some(toml::Value::String(value)) if value == "trusted" => trusted = true,
                Some(toml::Value::String(value)) if value == "untrusted" => return Ok(false),
                None => return Ok(false),
                _ => return Err(invalid_registry(&path)),
            }
        }
    }
    Ok(trusted)
}

fn client_uses_project(env: &AdapterEnv, client: &str, project_key: &str) -> Result<bool> {
    match client {
        CLIENT_KIMI => kimi_uses_project(env, project_key),
        CLIENT_CLAUDE => Ok(json_projects(&env.real_home.join(".claude.json"))?
            .keys()
            .any(|key| same_project(key, project_key))),
        CLIENT_CODEX => codex_trusts_project(env, project_key),
        _ => Ok(false),
    }
}

pub(crate) fn target_paths(env: &AdapterEnv, agent: &Agent) -> Result<Vec<TargetPaths>> {
    let mut targets = Vec::new();
    for client in agent_clients(agent)? {
        let mcp = mcp_target_for(env, agent, client)?;
        if client == CLIENT_CODEX && agent.scope == AgentScope::Project {
            // Binding the home directory must never treat the user profile as
            // a project config, including during cleanup and restore.
            let local_dir = mcp.path.parent().expect("project .codex directory");
            let canonical =
                |path: &Path| fs::canonicalize(path).unwrap_or_else(|_| path.to_owned());
            let default_dir = env.real_home.join(".codex");
            let user_dir = codex_user_dir(env);
            let local = canonical(local_dir);
            if local == canonical(&default_dir)
                || local == canonical(&user_dir)
                || (mcp.path.is_symlink()
                    && [default_dir, user_dir]
                        .iter()
                        .any(|dir| canonical(&mcp.path) == canonical(&dir.join("config.toml"))))
            {
                continue;
            }
        }
        targets.push(TargetPaths {
            client,
            skill_dir: skill_dir_for(env, agent, client)?,
            shared_dir: (client == CLIENT_CODEX && agent.scope == AgentScope::Global)
                .then(|| shared_skills(env)),
            mcp,
            active: true,
        });
    }
    Ok(targets)
}

// Explicit unbind/restore can clean managed entries without a working registry.
// Exclude clients with unreadable registries from both writes and cleanup.
fn detected_targets(
    env: &AdapterEnv,
    agent: &Agent,
    errors: &mut Vec<String>,
) -> Result<Vec<TargetPaths>> {
    let mut targets = target_paths(env, agent)?;
    if agent.scope == AgentScope::Project {
        let project = project_target(agent)?;
        let canonical = fs::canonicalize(&project).unwrap_or(project);
        let key = normalize_path(&store::path_string(&canonical));
        targets.retain_mut(
            |target| match client_uses_project(env, target.client, &key) {
                Ok(active) => {
                    target.active = active;
                    true
                }
                Err(err) => {
                    errors.push(format!("{}: {err}", client_label(target.client)));
                    false
                }
            },
        );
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
    shared: bool,
    name: String,
    version_dir: PathBuf,
}

struct DesiredMcp {
    key: String,
    entry: serde_json::Value,
}

/// Only an update of this particular package may replace its old native value.
/// An unrelated package can have identical arguments, so compare the key too.
pub(crate) struct PreviousMcp {
    pub key: String,
    pub manifest: serde_json::Value,
}

impl PreviousMcp {
    fn matches(&self, agent: &Agent, style: EntryStyle, key: &str, value: &serde_json::Value) -> bool {
        if self.key != key {
            return false;
        }
        let matches = |entry: &serde_json::Value| {
            mcp_config::render_entry(style, key, entry).is_ok_and(|expected| expected == *value)
        };
        matches(&self.manifest)
            || (key == SELF_MCP_KEY && matches(&for_agent(self.manifest.clone(), agent)))
    }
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
                        shared: agent.scope == AgentScope::Global
                            && agent.client == CLIENT_CODEX
                            && state.adopted_skills.get(CODEX_SHARED)
                                .and_then(|items| items.get(&name)) == Some(&config.package),
                        name,
                        version_dir: dir,
                    });
                }
            }
            PackageKind::Mcp => {
                let entry = store::mcp_manifest(&version_dir)?;
                mcps.push(DesiredMcp {
                    key: mcp_key_for(&config.package),
                    entry: if config.package == SELF_MCP_PACKAGE {
                        for_agent(entry, agent)
                    } else {
                        entry
                    },
                });
            }
        }
    }
    Ok(Desired { skills, mcps })
}

/// Whether an adopted native entry matches a stored MCP manifest (ignoring
/// inferred `type` differences).
pub fn mcp_manifest_matches(manifest: &serde_json::Value, entry: &serde_json::Value) -> bool {
    mcp_config::manifest_matches(manifest, entry)
}

fn path_lexists(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok()
}

fn link_target(path: &Path) -> Option<PathBuf> {
    // `fs::read_link` 在 Windows 上能以正常共享模式读取 junction 和 symlink；
    // 相对链接先按父目录解析，再 canonicalize 得到最终目标用于归属判断。
    let raw = fs::read_link(path).ok()?;
    let resolved = if raw.is_absolute() {
        raw
    } else {
        path.parent().unwrap_or_else(|| Path::new(".")).join(raw)
    };
    Some(fs::canonicalize(&resolved).unwrap_or(resolved))
}

/// 判断链接是否由 icydog 托管：解析后的最终目标必须位于 store 目录内。
/// 不在 store 内的同名目录/链接一律视为用户内容，绝不删除或覆盖。
pub(crate) fn managed_link_target(path: &Path, store_dir: &Path) -> Option<PathBuf> {
    let target = link_target(path)?;
    let store_canon = fs::canonicalize(store_dir).ok()?;
    if target.starts_with(&store_canon) {
        Some(target)
    } else {
        None
    }
}

pub(crate) fn create_dir_link(target: &Path, link: &Path) -> Result<()> {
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

pub(crate) fn remove_dir_link(path: &Path) -> Result<()> {
    #[cfg(windows)]
    {
        // RemoveDirectory 只删除 junction/symlink 这个重解析点本身，目标目录不受影响；
        // `junction::delete` 以独占方式打开，容易与 Agent 并发访问冲突。
        fs::remove_dir(path)?;
    }
    #[cfg(not(windows))]
    {
        fs::remove_file(path)?;
    }
    Ok(())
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
                "目标已存在且不是 icydog 管理的链接: {}",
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
    target: &TargetPaths,
    skills_dir: &Path,
    desired: &Desired,
    store_dir: &Path,
    dir_status: &mut Status,
    messages: &mut Vec<String>,
) {
    let desired_names: Vec<&str> = desired.skills.iter()
        .filter(|item| target.skill_root(item) == skills_dir)
        .map(|s| s.name.as_str()).collect();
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
    state: &State,
    target: &TargetPaths,
    desired: &Desired,
    store_dir: &Path,
    status: &mut Status,
    messages: &mut Vec<String>,
) {
    let mut dir_status = Status::Ok;
    for item in &desired.skills {
        let link_path = target.skill_root(item).join(&item.name);
        let (item_status, message) = inspect_skill_link(&link_path, &item.version_dir, store_dir);
        if item_status > dir_status {
            dir_status = item_status;
        }
        if let Some(message) = message {
            messages.push(message);
        }
    }
    if dir_status < Status::Conflict {
        let dirs = match target.skill_dirs(state) {
            Ok(dirs) => dirs,
            Err(err) => {
                *status = Status::Conflict;
                messages.push(err.to_string());
                return;
            }
        };
        for dir in dirs {
            scan_stale_links(target, dir, desired, store_dir, &mut dir_status, messages);
        }
    }
    if dir_status > *status {
        *status = dir_status;
    }
}

fn self_mcp_manifest(env: &AdapterEnv, state: &State, agent: &Agent) -> Option<serde_json::Value> {
    if state.packages.get(SELF_MCP_PACKAGE)?.kind != PackageKind::Mcp {
        return None;
    }
    store::mcp_manifest(&env.paths.store_dir().join(SELF_MCP_PACKAGE))
        .ok()
        .map(|entry| for_agent(entry, agent))
}

/// Remove icydog's own MCP entry from an agent's targets when it matches the
/// managed self package manifest. Used after unbinding the self config, where
/// apply no longer sees a binding and leaves the bare `icydog` key alone.
pub fn remove_self_mcp_entry(env: &AdapterEnv, state: &State, agent: &Agent) -> Result<()> {
    let Some(manifest) = self_mcp_manifest(env, state, agent) else {
        return Ok(());
    };
    let Ok(targets) = target_paths(env, agent) else {
        return Ok(());
    };
    for target in targets {
        let old = match mcp_config::read_entries(&target.mcp) {
            Ok(Some(old)) => old,
            Ok(None) => continue,
            Err(_) if !target.active => continue,
            Err(err) => return Err(err),
        };
        let Some(existing) = old.get(SELF_MCP_KEY) else {
            continue;
        };
        let expected = mcp_config::render_entry(target.mcp.style, SELF_MCP_KEY, &manifest).ok();
        if expected.as_ref() != Some(existing) {
            continue;
        }
        let mut new = old.clone();
        new.remove(SELF_MCP_KEY);
        mcp_config::write_entries(&target.mcp, Some(&old), &new)?;
    }
    Ok(())
}

/// The namespace alone does not prove a stale entry belongs to icydog.
fn owned_prefixed_entry(
    env: &AdapterEnv,
    state: &State,
    style: EntryStyle,
    key: &str,
    value: &serde_json::Value,
) -> bool {
    let Some(name) = key.strip_prefix(MCP_KEY_PREFIX) else { return false };
    name != SELF_MCP_PACKAGE
        && state.packages.get(name).is_some_and(|p| p.kind == PackageKind::Mcp)
        && store::validate_package_name(name).is_ok()
        && store::mcp_manifest(&env.paths.store_dir().join(name))
            .and_then(|manifest| mcp_config::render_entry(style, key, &manifest))
            .is_ok_and(|expected| expected == *value)
}

fn inspect_mcp_config(
    env: &AdapterEnv,
    state: &State,
    target: &TargetPaths,
    desired: &Desired,
    self_manifest: Option<&serde_json::Value>,
    status: &mut Status,
    messages: &mut Vec<String>,
) {
    let mut local = Status::Ok;
    let native = &target.mcp;
    let style = native.style;
    match mcp_config::read_entries(native) {
        Err(err) => {
            if target.active {
                local = Status::Conflict;
                messages.push(err.to_string());
            }
        }
        Ok(entries) => {
            let servers = entries.unwrap_or_default();
            for item in &desired.mcps {
                let expected = match mcp_config::render_entry(style, &item.key, &item.entry) {
                    Ok(expected) => expected,
                    Err(err) => {
                        local = Status::Conflict;
                        messages.push(err.to_string());
                        continue;
                    }
                };
                match servers.get(&item.key) {
                    None => {
                        if local < Status::Missing {
                            local = Status::Missing;
                        }
                        messages.push(format!("缺少 MCP 条目: {}", item.key));
                    }
                    Some(value) if value == &expected => {
                        // The running desktop is the self command. Do not try
                        // resolving a third-party executable via PATH or spawn it.
                        if item.key != SELF_MCP_KEY && crate::legacy::missing_command(&item.entry) {
                            local = local.max(Status::Missing);
                            messages.push(format!("MCP 可执行文件不存在: {}", item.key));
                        }
                    }
                    Some(_) => {
                        local = Status::Conflict;
                        messages.push(format!("refusing to overwrite unmanaged MCP entry: {}", item.key));
                    }
                }
            }
            let desired_keys: Vec<&str> =
                desired.mcps.iter().map(|m| m.key.as_str()).collect();
            let self_native = self_manifest
                .and_then(|manifest| mcp_config::render_entry(style, SELF_MCP_KEY, manifest).ok());
            for (key, value) in &servers {
                if desired_keys.contains(&key.as_str()) {
                    continue;
                }
                let stale = owned_prefixed_entry(env, state, style, key, value)
                    || (key == SELF_MCP_KEY && self_native.as_ref() == Some(value));
                if stale {
                    if local < Status::Drifted {
                        local = Status::Drifted;
                    }
                    messages.push(format!("存在多余的托管 MCP 条目: {key}"));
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
    inspect_agent_with_clients(env, state, agent, &mut Vec::new())
}

pub(crate) fn inspect_agent_with_clients(
    env: &AdapterEnv,
    state: &State,
    agent: &Agent,
    project_clients: &mut Vec<String>,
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

    let mut messages = Vec::new();
    let targets = match detected_targets(env, agent, &mut messages) {
        Ok(targets) => targets,
        Err(err) => return ("conflict".to_string(), Some(err.to_string())),
    };
    let store_dir = env.paths.store_dir();
    let mut status = if messages.is_empty() { Status::Ok } else { Status::Conflict };
    let self_manifest = if agent
        .configs
        .iter()
        .any(|name| state.configs.get(name).is_some_and(|config| config.package == SELF_MCP_PACKAGE))
    {
        self_mcp_manifest(env, state, agent)
    } else {
        None
    };

    let empty = Desired {
        skills: Vec::new(),
        mcps: Vec::new(),
    };
    for target in &targets {
        if agent.scope == AgentScope::Project && target.active {
            project_clients.push(client_label(target.client).to_owned());
        }
        let target_desired = if target.active { &desired } else { &empty };
        inspect_skill_entries(state, target, target_desired, &store_dir, &mut status, &mut messages);
        inspect_mcp_config(
            env,
            state,
            target,
            target_desired,
            self_manifest.as_ref(),
            &mut status,
            &mut messages,
        );
    }

    if status == Status::Ok && agent.scope == AgentScope::Project && project_clients.is_empty() {
        (
            "pending".to_string(),
            Some("绑定已保存，尚未写入。请用 Claude Code 或 Kimi Code 打开此目录，或在 Codex 中信任此目录，然后重新应用。".to_string()),
        )
    } else if status == Status::Ok {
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

/// 把一个 Agent 的期望状态落到对应客户端目录：创建/更新 store 内的 skill 链接、
/// 清理多余的托管链接和 MCP 条目、按需合并写入 MCP 配置。
/// 写入前先整体校验冲突并渲染全部 MCP 条目，任何冲突都会在任何写入前中止。
pub fn apply_agent(env: &AdapterEnv, state: &State, agent: &Agent) -> Result<Vec<String>> {
    let report = apply_agent_with_previous_mcp(env, state, agent, None)?;
    if report.errors.is_empty() {
        Ok(report.changed)
    } else {
        Err(CoreError::msg(report.errors.join("；")))
    }
}

/// Shared by ordinary apply and the read-only check before replacing a
/// snapshot. A conflict on *any* binding aborts an agent's entire write.
fn validate_target(
    store_dir: &Path,
    state: &State,
    agent: &Agent,
    target: &TargetPaths,
    target_desired: &Desired,
    old_mcp: Option<&serde_json::Map<String, serde_json::Value>>,
    previous: Option<&PreviousMcp>,
) -> Result<Vec<(String, serde_json::Value)>> {
    target.managed_shared_dir(state)?;
    for item in &target_desired.skills {
        let link_path = target.skill_root(item).join(&item.name);
        if path_lexists(&link_path) && managed_link_target(&link_path, store_dir).is_none() {
            return Err(CoreError::msg(format!(
                "refusing to overwrite unmanaged skill entry: {}",
                link_path.display()
            )));
        }
    }
    let mut rendered = Vec::with_capacity(target_desired.mcps.len());
    for item in &target_desired.mcps {
        let expected = mcp_config::render_entry(target.mcp.style, &item.key, &item.entry)?;
        if agent.scope == AgentScope::Global
            && agent.client == CLIENT_CODEX
            && item.key == "icydog-node_repl"
            && state.adopted_mcps.get(CLIENT_CODEX).is_some_and(|m| m.contains_key("node_repl"))
            && crate::codex_repl::bundled(CLIENT_CODEX, "node_repl", &item.entry)
            && old_mcp.is_some_and(|m| match m.get(&item.key) {
                Some(entry) => entry != &expected,
                None => m.contains_key("node_repl"),
            })
        {
            return Err(CoreError::msg("Codex node_repl registration changed"));
        }
        if let Some(existing) = old_mcp.and_then(|m| m.get(&item.key))
            && existing != &expected
            && !previous.is_some_and(|old| {
                old.matches(agent, target.mcp.style, &item.key, existing)
            })
        {
            return Err(CoreError::msg(format!(
                "refusing to overwrite unmanaged MCP entry: {}",
                item.key
            )));
        }
        rendered.push((item.key.clone(), expected));
    }
    Ok(rendered)
}

/// The old manifest proves ownership until *all* bound agents can migrate.
/// Do not lose it while a project is offline or one of its clients is broken.
pub(crate) fn preflight_mcp_snapshot(
    env: &AdapterEnv,
    state: &State,
    package: &str,
    staged: &Path,
) -> Result<Option<PreviousMcp>> {
    let key = mcp_key_for(package);
    let incoming = store::mcp_manifest(staged)?;
    let store_dir = env.paths.store_dir();
    let is_bound = |agent: &Agent| {
        agent.configs.iter().any(|name| {
            state.configs.get(name).is_some_and(|config| config.package == package)
        })
    };
    // An unbound package can be reimported to repair a missing snapshot.
    let previous = if state.agents.values().any(is_bound) {
        Some(PreviousMcp {
            key: key.clone(),
            manifest: store::mcp_manifest(&store_dir.join(package))?,
        })
    } else {
        None
    };
    // Restore and uninstall also inspect clients that have been hidden from
    // the graph. Their pre-existing entries must not become stale by import.
    let unlisted: Vec<_> = supported_clients()
        .iter()
        .filter(|client| !state.agents.contains_key(&format!("{client}:global")))
        .map(|client| global_agent(client))
        .collect();
    for agent in state.agents.values().chain(&unlisted) {
        let bound = is_bound(agent);
        let (targets, desired) = if bound {
            let mut errors = Vec::new();
            let targets = detected_targets(env, agent, &mut errors)?;
            if !errors.is_empty() {
                return Err(CoreError::msg(errors.join("；")));
            }
            let mut desired = desired_for_agent(env, state, agent)?;
            if let Some(item) = desired.mcps.iter_mut().find(|mcp| mcp.key == key) {
                item.entry = incoming.clone();
            }
            (targets, Some(desired))
        } else {
            // An unrelated missing project must not block a new import.
            let Ok(targets) = target_paths(env, agent) else { continue };
            (targets, None)
        };
        for target in targets {
            // DeepSeek Harness writes several separate profile files.
            for native in mcp_config::cleanup_targets(&target.mcp) {
                if bound {
                    native.path.try_exists()?;
                }
                let entries = match mcp_config::read_entries(&native) {
                    Ok(entries) => entries,
                    Err(_) if !bound => continue,
                    Err(err) => return Err(err),
                };
                if let Some(existing) = entries.as_ref().and_then(|map| map.get(&key)) {
                    // A matching new value alone would make stale-entry cleanup
                    // erase a manual entry, even without an active binding.
                    let owned = bound && previous.as_ref().is_some_and(|old| {
                        old.matches(agent, native.style, &key, existing)
                    });
                    if !owned && mcp_config::render_entry(native.style, &key, &incoming)
                        .is_ok_and(|value| value == *existing)
                    {
                        return Err(CoreError::msg(format!(
                            "refusing to overwrite unmanaged MCP entry: {key}"
                        )));
                    }
                }
                if target.active
                    && let Some(desired) = &desired
                {
                    validate_target(
                        &store_dir,
                        state,
                        agent,
                        &target,
                        desired,
                        entries.as_ref(),
                        previous.as_ref(),
                    )?;
                }
            }
        }
    }
    Ok(previous)
}

/// Stale bindings never authorize overwriting an entry edited by the user.
pub(crate) fn apply_agent_with_previous_mcp(
    env: &AdapterEnv,
    state: &State,
    agent: &Agent,
    previous: Option<&PreviousMcp>,
) -> Result<AgentReport> {
    let mut report = AgentReport::default();
    if agent.scope == AgentScope::Project && project_target(agent).is_err() {
        // 项目目录被用户删除时不要重新创建它。
        return Ok(report);
    }
    let desired = desired_for_agent(env, state, agent)?;
    let store_dir = env.paths.store_dir();
    let targets = if desired.skills.is_empty() && desired.mcps.is_empty() {
        target_paths(env, agent)?
    } else {
        detected_targets(env, agent, &mut report.errors)?
    };

    // Pre-validate conflicts and render desired MCP entries before writing anything.
    let empty = Desired {
        skills: Vec::new(),
        mcps: Vec::new(),
    };
    let mut mcp_snapshots = Vec::with_capacity(targets.len());
    for target in &targets {
        let target_desired = if target.active { &desired } else { &empty };
        let old_mcp = match mcp_config::read_entries(&target.mcp) {
            Ok(entries) => entries,
            Err(_) if !target.active => None,
            Err(err) => return Err(err),
        };
        let rendered = validate_target(
            &store_dir, state, agent, target, target_desired, old_mcp.as_ref(), previous,
        )?;
        mcp_snapshots.push((old_mcp, rendered));
    }

    let mut changed: Vec<String> = Vec::new();
    let mut managed_relative_links: Vec<String> = Vec::new();
    let mut removed_relative_links: Vec<String> = Vec::new();
    let self_manifest = if agent
        .configs
        .iter()
        .any(|name| state.configs.get(name).is_some_and(|config| config.package == SELF_MCP_PACKAGE))
    {
        self_mcp_manifest(env, state, agent)
    } else {
        None
    };

    for (target, (old_mcp, rendered)) in targets.iter().zip(mcp_snapshots) {
        let mut removed_skill = false;
        let target_desired = if target.active { &desired } else { &empty };
        let skills_dir = &target.skill_dir;
        for item in &target_desired.skills {
            let dir = target.skill_root(item);
            fs::create_dir_all(dir)?;
            let link_path = dir.join(&item.name);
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

        // Remove stale managed skill links in the same root they came from.
        for dir in target.skill_dirs(state)? {
            let Ok(entries) = fs::read_dir(dir) else { continue };
            let desired_names: Vec<&str> = target_desired
                .skills
                .iter()
                .filter(|item| target.skill_root(item) == dir)
                .map(|s| s.name.as_str())
                .collect();
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().into_owned();
                if desired_names.contains(&name.as_str()) {
                    continue;
                }
                let path = entry.path();
                if managed_link_target(&path, &store_dir).is_some() {
                    remove_dir_link(&path)?;
                    removed_skill |= dir == skills_dir;
                    if let Some(rel) = relative_link_path(agent, &path) {
                        removed_relative_links.push(rel);
                    }
                    changed.push(format!("remove {}", path.display()));
                }
            }
        }

        // Merge MCP managed entries into the native config file.
        let desired_keys: Vec<&str> = target_desired
            .mcps
            .iter()
            .map(|m| m.key.as_str())
            .collect();
        let self_native = self_manifest.as_ref().and_then(|manifest| {
            mcp_config::render_entry(target.mcp.style, SELF_MCP_KEY, manifest).ok()
        });
        let mut servers = old_mcp.clone().unwrap_or_default();
        let mut mcp_changed = false;
        // A project can stop using this client in the same operation that
        // replaces its manifest. Clean only the exact previously bound value.
        let retired = previous.filter(|old| {
            !target.active && desired.mcps.iter().any(|item| item.key == old.key)
        });
        let extra_keys: Vec<String> = servers
            .iter()
            .filter(|(key, value)| {
                !desired_keys.contains(&key.as_str())
                    && (owned_prefixed_entry(env, state, target.mcp.style, key, value)
                        || (key.as_str() == SELF_MCP_KEY && self_native.as_ref() == Some(*value))
                        || retired.is_some_and(|old| old.matches(agent, target.mcp.style, key, value)))
            })
            .map(|(key, _)| key.clone())
            .collect();
        for key in extra_keys {
            servers.remove(&key);
            mcp_changed = true;
            changed.push(format!("remove mcp {key}"));
        }
        for (key, native) in rendered {
            if servers.get(&key) != Some(&native) {
                servers.insert(key.clone(), native);
                mcp_changed = true;
                changed.push(format!("mcp {key}"));
            }
        }
        // 只在托管条目实际变化时才写用户的 MCP 配置文件，避免无意义重写。
        if mcp_changed {
            // Skill linking and preflight of other targets may have taken time.
            if mcp_config::read_entries(&target.mcp)? != old_mcp {
                return Err(CoreError::msg(format!(
                    "MCP config changed during apply: {}",
                    target.mcp.path.display()
                )));
            }
            mcp_config::write_entries(&target.mcp, old_mcp.as_ref(), &servers)?;
            if agent.scope == AgentScope::Project
                && servers.is_empty()
                && target.mcp.kind == FileKind::JsonMcpServers
            {
                mcp_config::prune_empty_json_servers(&target.mcp.path)?;
            }
        }
        if agent.scope == AgentScope::Project
            && (removed_skill
                || (target.mcp.kind == FileKind::JsonMcpServers
                    && mcp_changed
                    && (!target.active || servers.is_empty())))
        {
            // An inactive client can have both leftover MCP entries and an
            // empty skills tree. Leave unrelated empty directories alone.
            let _ = fs::remove_dir(skills_dir);
            if let Some(parent) = skills_dir.parent() {
                let _ = fs::remove_dir(parent);
            }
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

    report.changed = changed;
    Ok(report)
}

/// Changes and per-client errors from applying or restoring an agent.
#[derive(Debug, Default)]
pub(crate) struct AgentReport {
    pub changed: Vec<String>,
    pub errors: Vec<String>,
}

/// 把管理中的 skill 链接还原成实体目录、删除写入的 MCP 条目。
/// 用于卸载前还原：扫描客户端 skills 目录里所有指向 store 的链接并复制回实体目录，
/// 同时按托管规则移除 `icydog-*` 与自身 `icydog` MCP 条目，保留用户未托管内容。
pub(crate) fn restore_agent(env: &AdapterEnv, state: &State, agent: &Agent) -> AgentReport {
    let mut report = AgentReport::default();
    if agent.scope == AgentScope::Project && project_target(agent).is_err() {
        return report;
    }
    let targets = match target_paths(env, agent) {
        Ok(targets) => targets,
        Err(err) => {
            report.errors.push(err.to_string());
            return report;
        }
    };
    let store_dir = env.paths.store_dir();
    let self_manifest = self_mcp_manifest(env, state, agent);
    let mut restored_relative: Vec<String> = Vec::new();
    for target in &targets {
        let dirs = match target.skill_dirs(state) {
            Ok(dirs) => dirs,
            Err(err) => {
                report.errors.push(err.to_string());
                continue;
            }
        };
        for dir in dirs {
            let Ok(entries) = fs::read_dir(dir) else { continue };
            for entry in entries.flatten() {
                let link_path = entry.path();
                let Some(link_target) = managed_link_target(&link_path, &store_dir) else {
                    continue;
                };
                match restore_link_to_dir(&link_path, &link_target) {
                    Ok(()) => {
                        if let Some(rel) = relative_link_path(agent, &link_path) {
                            restored_relative.push(rel);
                        }
                        report.changed.push(format!("restore skill {}", link_path.display()));
                    }
                    Err(err) => report.errors.push(format!(
                        "{}: {err}",
                        link_path.display()
                    )),
                }
            }
        }
        let style = target.mcp.style;
        match mcp_config::read_entries(&target.mcp) {
            Ok(Some(entries)) => {
                let self_native = self_manifest
                    .as_ref()
                    .and_then(|manifest| mcp_config::render_entry(style, SELF_MCP_KEY, manifest).ok());
                let mut managed: Vec<String> = Vec::new();
                for (key, value) in &entries {
                    let is_self = key == SELF_MCP_KEY && self_native.as_ref() == Some(value);
                    if owned_prefixed_entry(env, state, style, key, value) || is_self {
                        managed.push(key.clone());
                    }
                }
                if !managed.is_empty() {
                    let mut remaining = entries.clone();
                    for key in &managed {
                        remaining.remove(key);
                    }
                    match mcp_config::write_entries(&target.mcp, Some(&entries), &remaining) {
                        Ok(()) => {
                            for key in managed {
                                report.changed.push(format!("remove mcp {key}"));
                            }
                        }
                        Err(err) => report.errors.push(err.to_string()),
                    }
                }
            }
            Ok(None) => {}
            Err(err) => report.errors.push(err.to_string()),
        }
    }
    if let Some(project) = agent.target.as_deref()
        && !restored_relative.is_empty()
        && let Err(err) =
            update_project_exclude(Path::new(project), &[], &restored_relative)
    {
        report.errors.push(err.to_string());
    }
    report
}

/// 把指向 store 的链接替换为包含快照内容的真实目录；先复制再删链接，任一步失败都保留原链接。
fn restore_link_to_dir(link_path: &Path, target_dir: &Path) -> Result<()> {
    if !target_dir.is_dir() {
        return Err(CoreError::msg(format!(
            "store snapshot missing: {}",
            target_dir.display()
        )));
    }
    let parent = link_path
        .parent()
        .ok_or_else(|| CoreError::msg("skill link has no parent directory"))?;
    let name = link_path
        .file_name()
        .map(|value| value.to_string_lossy().into_owned())
        .unwrap_or_default();
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let temp = parent.join(format!(
        ".icydog-restore-{name}-{}-{nanos}",
        std::process::id()
    ));
    if let Err(err) = store::copy_source_tree(target_dir, &temp) {
        let _ = fs::remove_dir_all(&temp);
        return Err(err);
    }
    if let Err(err) = remove_dir_link(link_path) {
        let _ = fs::remove_dir_all(&temp);
        return Err(err);
    }
    if let Err(err) = fs::rename(&temp, link_path) {
        let _ = fs::remove_dir_all(&temp);
        // 尽量把链接建回去，避免 skill 直接消失。
        let _ = create_dir_link(target_dir, link_path);
        return Err(err.into());
    }
    Ok(())
}

pub(crate) fn relative_link_path(agent: &Agent, link_path: &Path) -> Option<String> {
    if agent.scope != AgentScope::Project {
        return None;
    }
    let project_root = Path::new(agent.target.as_deref()?);
    let rel = link_path.strip_prefix(project_root).ok()?;
    let rel_str = rel.to_string_lossy().replace('\\', "/");
    Some(format!("/{rel_str}"))
}

/// 维护项目 `.git/info/exclude` 中的托管链接路径，避免写入的链接污染 git 状态；
/// 支持普通仓库与 `.git` 为文件（worktree / submodule 的 gitdir 指针）的情况。
pub(crate) fn update_project_exclude(
    project_root: &Path,
    add_paths: &[String],
    remove_paths: &[String],
) -> Result<()> {
    let dot_git = project_root.join(".git");
    let git_dir = if dot_git.is_dir() {
        dot_git
    } else {
        let resolved = fs::read_to_string(&dot_git)
            .ok()
            .and_then(|text| {
                text.trim()
                    .strip_prefix("gitdir:")
                    .map(|value| PathBuf::from(value.trim()))
            })
            .map(|path| {
                if path.is_absolute() {
                    path
                } else {
                    project_root.join(path)
                }
            });
        match resolved {
            Some(path) if path.is_dir() => path,
            _ => return Ok(()),
        }
    };
    let info_dir = git_dir.join("info");
    fs::create_dir_all(&info_dir)?;
    let exclude = info_dir.join("exclude");
    let original = match fs::read(&exclude) {
        Ok(bytes) => bytes,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Vec::new(),
        Err(err) => return Err(err.into()),
    };
    // Git 排除文件不一定是 UTF-8。仅删除带匹配标记的规则，保留用户及旧版的无标记行。
    const MARKER: &[u8] = b"# icydog: ";
    let (bom, body) = original.split_at(if original.starts_with(b"\xef\xbb\xbf") { 3 } else { 0 });
    let mut lines = body.split_inclusive(|b| *b == b'\n').peekable();
    let mut kept = Vec::with_capacity(body.len());
    while let Some(line) = lines.next() {
        if let Some(path) = line.trim_ascii_end().strip_prefix(MARKER)
            && remove_paths.iter().any(|item| item.as_bytes() == path)
            && lines.peek().is_some_and(|rule| rule.trim_ascii_end() == path)
        {
            lines.next();
            continue;
        }
        kept.extend_from_slice(line);
    }

    // 前置新增规则，避免给用户最后一行补换行或改变其原有换行格式。
    let mut updated = bom.to_vec();
    let mut existing: std::collections::HashSet<&[u8]> = kept
        .split(|b| *b == b'\n')
        .map(|line| line.trim_ascii_end())
        .collect();
    for path in add_paths {
        if !path.contains(['\r', '\n']) && existing.insert(path.as_bytes()) {
            updated.extend_from_slice(MARKER);
            updated.extend_from_slice(path.as_bytes());
            updated.push(b'\n');
            updated.extend_from_slice(path.as_bytes());
            updated.push(b'\n');
        }
    }
    updated.extend_from_slice(&kept);
    if updated != original {
        crate::state::atomic_write(&exclude, &updated)?;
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
        assert!(is_link_entry(&link));
        assert_eq!(
            managed_link_target(&link, tmp.path()),
            Some(fs::canonicalize(&target).unwrap())
        );
        remove_dir_link(&link).unwrap();
        assert!(!link.exists());
        assert!(!path_lexists(&link));
        assert!(target.join("SKILL.md").exists());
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
