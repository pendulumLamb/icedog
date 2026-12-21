use crate::adapters::{self, CLIENT_ALL};
use crate::error::{CoreError, Result};
use crate::model::{Agent, AgentScope, State, SCHEMA_VERSION};
use std::fs::{self, OpenOptions};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Clone)]
pub struct IcedogPaths {
    pub root: PathBuf,
}

impl IcedogPaths {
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

pub fn load_state_from(paths: &IcedogPaths) -> Result<State> {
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
        migrate_project_agents(&mut state);
        state.schema_version = SCHEMA_VERSION;
        save_state_to(paths, &state)?;
    }
    Ok(state)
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

fn migrate_legacy_state(paths: &IcedogPaths, mut value: toml::Value) -> Result<State> {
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
    state.schema_version = SCHEMA_VERSION;
    save_state_to(paths, &state)?;
    Ok(state)
}

pub fn save_state_to(paths: &IcedogPaths, state: &State) -> Result<()> {
    fs::create_dir_all(&paths.root)?;
    let text = toml::to_string_pretty(state)?;
    atomic_write(&paths.state_file(), text.as_bytes())
}

pub fn atomic_write(path: &Path, bytes: &[u8]) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension(format!(
        "{}.{}.{}.tmp",
        path.extension().and_then(|v| v.to_str()).unwrap_or("tmp"),
        std::process::id(),
        TEMP_COUNTER.fetch_add(1, Ordering::Relaxed)
    ));
    fs::write(&tmp, bytes)?;
    if let Err(err) = fs::rename(&tmp, path) {
        let _ = fs::remove_file(&tmp);
        return Err(err.into());
    }
    Ok(())
}

/// Run an operation under the exclusive state lock and load the current state.
pub fn with_state_lock<T>(paths: &IcedogPaths, f: impl FnOnce(&mut State) -> Result<T>) -> Result<T> {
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
        f(&mut state)
    })();
    let _ = lock.unlock();
    result
}

pub fn load_layout(paths: &IcedogPaths) -> Result<serde_json::Value> {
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

pub fn save_layout(paths: &IcedogPaths, value: &serde_json::Value) -> Result<()> {
    let text = serde_json::to_string_pretty(value)?;
    atomic_write(&paths.layout_file(), text.as_bytes())
}

pub fn ensure_dir(path: &Path) -> Result<()> {
    fs::create_dir_all(path).map_err(CoreError::from)
}
