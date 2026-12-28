use crate::adapters::{self, CLIENT_ALL};
use crate::error::{CoreError, Result};
use crate::model::{Agent, AgentScope, Config, PackageKind, State, SCHEMA_VERSION};
use std::fs::{self, OpenOptions};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Clone)]
pub struct IcydogPaths {
    pub root: PathBuf,
}

impl IcydogPaths {
    pub fn new(root: PathBuf) -> Self {
        Self { root }
    }

    pub fn store_dir(&self) -> PathBuf {
        self.root.join("store")
    }

    pub fn state_file(&self) -> PathBuf {
        self.root.join("state.toml")
    }

    pub fn layout_file(&self) -> PathBuf {
        self.root.join("ui-layout.json")
    }

    pub fn cache_dir(&self) -> PathBuf {
        self.root.join("cache")
    }

    pub fn targets_dir(&self) -> PathBuf {
        self.root.join("targets")
    }

    fn lock_file(&self) -> PathBuf {
        self.root.join(".lock")
    }
}

/// 读取 state.toml；旧格式（legacy `versions`、低版本 schema）会就地迁移并写回。
/// 写操作必须经 `with_state_lock` 调用，避免迁移与写回并发；读操作也走这里以触发器迁移。
pub fn load_state_from(paths: &IcydogPaths) -> Result<State> {
    let file = paths.state_file();
    if !file.exists() {
        return Ok(State::default());
    }
    let text = fs::read_to_string(&file)?;
    if text.trim().is_empty() {
        return Ok(State::default());
    }
    let value: toml::Value = toml::from_str(&text)?;
    let has_legacy_versions = value
        .get("packages")
        .and_then(|v| v.as_table())
        .is_some_and(|packages| {
            packages
                .values()
                .any(|pkg| pkg.get("versions").is_some())
        });
    if has_legacy_versions {
        return migrate_legacy_state(paths, value);
    }
    let mut state: State = toml::from_str(&text)?;
    if state.schema_version > SCHEMA_VERSION {
        return Err(CoreError::msg(format!(
            "unsupported state schema version: {} (this build supports up to {SCHEMA_VERSION})",
            state.schema_version
        )));
    }
    if state.schema_version < SCHEMA_VERSION {
        state.legacy_packages = state.packages.keys().cloned().collect();
        if state.schema_version < 4 {
            migrate_project_agents(&mut state);
            migrate_mcp_config_names(&mut state);
        }
        state.schema_version = SCHEMA_VERSION;
        save_state_to(paths, &state)?;
    }
    Ok(state)
}

/// v3 → v4: an MCP package has exactly one config, named after the package.
/// Older states used `<package>-default` and could hold several configs for
/// one MCP package; bindings are merged into the canonical config.
fn migrate_mcp_config_names(state: &mut State) {
    let packages: Vec<String> = state
        .packages
        .iter()
        .filter(|(_, package)| package.kind == PackageKind::Mcp)
        .map(|(name, _)| name.clone())
        .collect();
    for package in packages {
        if state
            .configs
            .get(&package)
            .is_some_and(|config| config.package != package)
        {
            continue;
        }
        let names: Vec<String> = state
            .configs
            .iter()
            .filter(|(_, config)| config.package == package)
            .map(|(name, _)| name.clone())
            .collect();
        let Some(first) = names.first() else {
            continue;
        };
        if names.len() == 1 && first == &package {
            continue;
        }
        let enabled = names
            .iter()
            .filter_map(|name| state.configs.get(name))
            .any(|config| config.enabled);
        for agent in state.agents.values_mut() {
            let mut bound = false;
            let mut next = Vec::with_capacity(agent.configs.len());
            for bound_name in std::mem::take(&mut agent.configs) {
                if names.contains(&bound_name) {
                    if !bound {
                        bound = true;
                        next.push(package.clone());
                    }
                } else {
                    next.push(bound_name);
                }
            }
            agent.configs = next;
        }
        for name in &names {
            state.configs.remove(name);
        }
        state.configs.insert(
            package.clone(),
            Config {
                package,
                enabled,
                disabled_skills: Vec::new(),
            },
        );
    }
}

/// v2 → v3: per-client project agents of the same project directory are merged
/// into one project agent with the wildcard client, which applies to every
/// supported client.
fn migrate_project_agents(state: &mut State) {
    let legacy: Vec<(String, Agent)> = state
        .agents
        .iter()
        .filter(|(_, agent)| {
            agent.scope == AgentScope::Project
                && agent.client != CLIENT_ALL
                && adapters::is_supported_client(&agent.client)
        })
        .map(|(id, agent)| (id.clone(), agent.clone()))
        .collect();
    if legacy.is_empty() {
        return;
    }
    for (id, _) in &legacy {
        state.agents.remove(id);
    }
    // Legacy agents are ordered by id, so bindings merge deterministically.
    for (_, agent) in legacy {
        let Some(target) = agent.target else {
            continue;
        };
        let project_id = format!("{CLIENT_ALL}:project:{target}");
        let project = state.agents.entry(project_id).or_insert_with(|| Agent {
            client: CLIENT_ALL.to_string(),
            scope: AgentScope::Project,
            target: Some(target),
            configs: Vec::new(),
        });
        for config in agent.configs {
            if !project.configs.contains(&config) {
                project.configs.push(config);
            }
        }
    }
}

fn migrate_legacy_state(paths: &IcydogPaths, mut value: toml::Value) -> Result<State> {
    if let Some(packages) = value.get_mut("packages").and_then(|v| v.as_table_mut()) {
        let names: Vec<String> = packages.keys().cloned().collect();
        for pkg_name in names {
            let Some(pkg_table) = packages.get_mut(&pkg_name).and_then(|v| v.as_table_mut()) else {
                continue;
            };
            let Some(versions) = pkg_table.remove("versions") else {
                continue;
            };
            let versions_table = versions.as_table();
            let chosen = versions_table.and_then(|t| t.iter().next_back());
            let digest = chosen
                .and_then(|(_, v)| v.get("digest"))
                .and_then(|d| d.as_str())
                .unwrap_or("")
                .to_string();
            pkg_table.insert("digest".to_string(), toml::Value::String(digest));
            if let Some(commit) = chosen
                .and_then(|(_, v)| v.get("commit"))
                .and_then(|d| d.as_str())
            {
                pkg_table.insert("commit".to_string(), toml::Value::String(commit.to_string()));
            }
            if let Some((version_name, _)) = chosen {
                let store_pkg = paths.store_dir().join(&pkg_name);
                let old = store_pkg.join(version_name);
                if old.is_dir() {
                    let temp = paths
                        .cache_dir()
                        .join("tmp")
                        .join(format!("migrate-{pkg_name}"));
                    if let Some(parent) = temp.parent() {
                        let _ = fs::create_dir_all(parent);
                    }
                    let _ = fs::remove_dir_all(&temp);
                    if fs::rename(&old, &temp).is_ok() {
                        let _ = fs::remove_dir_all(&store_pkg);
                        let _ = fs::rename(&temp, &store_pkg);
                    }
                }
            }
        }
    }
    if let Some(configs) = value.get_mut("configs").and_then(|v| v.as_table_mut()) {
        let keys: Vec<String> = configs.keys().cloned().collect();
        for key in keys {
            if let Some(table) = configs.get_mut(&key).and_then(|v| v.as_table_mut()) {
                table.remove("version");
            }
        }
    }
    if let Some(table) = value.as_table_mut() {
        table.insert(
            "schema_version".to_string(),
            toml::Value::Integer(SCHEMA_VERSION as i64),
        );
    }
    let mut state: State = value
        .try_into()
        .map_err(|err: toml::de::Error| CoreError::TomlDe(err))?;
    migrate_project_agents(&mut state);
    migrate_mcp_config_names(&mut state);
    state.legacy_packages = state.packages.keys().cloned().collect();
    state.schema_version = SCHEMA_VERSION;
    save_state_to(paths, &state)?;
    Ok(state)
}

pub fn save_state_to(paths: &IcydogPaths, state: &State) -> Result<()> {
    fs::create_dir_all(&paths.root)?;
    let text = toml::to_string_pretty(state)?;
    atomic_write(&paths.state_file(), text.as_bytes())
}

/// 原子写入用户配置与状态文件：先写同目录临时文件并落盘，再 rename 覆盖，
/// 避免写到一半崩溃留下半截配置。
/// - 目标是符号链接（例如 dotfiles 管理的配置）时写入链接指向的真实文件，保留链接本身；
/// - Unix 下沿用目标文件原有权限，新建文件默认 0600（这些配置可能含 API key / token）。
pub fn atomic_write(path: &Path, bytes: &[u8]) -> Result<()> {
    use std::io::Write;
    let target = match fs::symlink_metadata(path) {
        Ok(meta) if meta.file_type().is_symlink() => {
            fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
        }
        _ => path.to_path_buf(),
    };
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp = target.with_extension(format!(
        "{}.{}.{}.tmp",
        target.extension().and_then(|v| v.to_str()).unwrap_or("tmp"),
        std::process::id(),
        TEMP_COUNTER.fetch_add(1, Ordering::Relaxed)
    ));
    let write_result = (|| -> std::io::Result<()> {
        let mut file = fs::File::create(&tmp)?;
        file.write_all(bytes)?;
        // 尽力刷盘；个别虚拟文件系统不支持 fsync，失败不阻断写入。
        let _ = file.sync_all();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(&target)
                .map(|meta| meta.permissions().mode() & 0o777)
                .unwrap_or(0o600);
            let _ = fs::set_permissions(&tmp, fs::Permissions::from_mode(mode));
        }
        Ok(())
    })();
    if let Err(err) = write_result {
        let _ = fs::remove_file(&tmp);
        return Err(err.into());
    }
    if let Err(err) = fs::rename(&tmp, &target) {
        let _ = fs::remove_file(&tmp);
        return Err(err.into());
    }
    Ok(())
}

/// 在独占文件锁内加载最新 state 并执行写操作；锁跨进程生效（CLI / MCP / 桌面端共用）。
/// 锁在闭包返回后释放，闭包内的保存与 apply 不会被其他写进程打断。
pub fn with_state_lock<T>(paths: &IcydogPaths, f: impl FnOnce(&mut State) -> Result<T>) -> Result<T> {
    fs::create_dir_all(&paths.root)?;
    let lock = OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(paths.lock_file())?;
    lock.lock()?;
    let result = (|| {
        let mut state = load_state_from(paths)?;
        crate::uninstall::finish_archive(paths, &mut state)?;
        f(&mut state)
    })();
    let _ = lock.unlock();
    result
}

pub fn load_layout(paths: &IcydogPaths) -> Result<serde_json::Value> {
    let file = paths.layout_file();
    if !file.exists() {
        return Ok(serde_json::json!({}));
    }
    let text = fs::read_to_string(file)?;
    if text.trim().is_empty() {
        return Ok(serde_json::json!({}));
    }
    Ok(serde_json::from_str(&text)?)
}

pub fn save_layout(paths: &IcydogPaths, value: &serde_json::Value) -> Result<()> {
    let text = serde_json::to_string_pretty(value)?;
    atomic_write(&paths.layout_file(), text.as_bytes())
}

pub fn ensure_dir(path: &Path) -> Result<()> {
    fs::create_dir_all(path).map_err(CoreError::from)
}
