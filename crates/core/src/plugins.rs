//! Native plugin registries of agents: list installed plugins and toggle
//! their enabled flag directly in each client's own config files. Unlike
//! skills/MCP this is not part of icedog's desired state — it mirrors what
//! the user would do inside the agent itself.

use crate::adapters::{self, AdapterEnv};
use crate::error::{CoreError, Result};
use crate::model::{Agent, AgentScope};
use crate::state;
use jsonc_parser::ParseOptions;
use serde::Serialize;
use serde_json::{Map, Value};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentPlugin {
    pub id: String,
    pub name: String,
    pub version: Option<String>,
    pub description: Option<String>,
    pub enabled: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentPlugins {
    pub supported: bool,
    pub plugins: Vec<AgentPlugin>,
}

fn plugin(
    id: impl Into<String>,
    name: impl Into<String>,
    version: Option<String>,
    description: Option<String>,
    enabled: bool,
) -> AgentPlugin {
    AgentPlugin {
        id: id.into(),
        name: name.into(),
        version,
        description,
        enabled,
    }
}

fn msg(text: impl Into<String>) -> CoreError {
    CoreError::msg(text.into())
}

fn read_json(path: &Path) -> Result<Option<Value>> {
    if !path.exists() {
        return Ok(None);
    }
    let text = fs::read_to_string(path)?;
    if text.trim().is_empty() {
        return Ok(None);
    }
    let value: Value = serde_json::from_str(&text)
        .map_err(|e| msg(format!("invalid JSON in {}: {e}", path.display())))?;
    Ok(Some(value))
}

// opencode config may be JSONC; comments are dropped when writing back.
fn read_jsonc(path: &Path) -> Result<Option<Value>> {
    if !path.exists() {
        return Ok(None);
    }
    let text = fs::read_to_string(path)?;
    if text.trim().is_empty() {
        return Ok(None);
    }
    let value: Value = jsonc_parser::parse_to_serde_value(&text, &ParseOptions::default())
        .map_err(|e| msg(format!("invalid JSON in {}: {e}", path.display())))?;
    Ok(Some(value))
}

fn write_json(path: &Path, value: &Value) -> Result<()> {
    let text = serde_json::to_string_pretty(value).map_err(|e| msg(e.to_string()))?;
    state::atomic_write(path, format!("{text}\n").as_bytes())
}

fn read_yaml(path: &Path) -> Result<Option<serde_yaml::Value>> {
    if !path.exists() {
        return Ok(None);
    }
    let text = fs::read_to_string(path)?;
    if text.trim().is_empty() {
        return Ok(None);
    }
    let value: serde_yaml::Value = serde_yaml::from_str(&text)
        .map_err(|e| msg(format!("invalid YAML in {}: {e}", path.display())))?;
    Ok(Some(value))
}

fn write_yaml(path: &Path, value: &serde_yaml::Value) -> Result<()> {
    let text = serde_yaml::to_string(value).map_err(|e| msg(format!("failed to write YAML: {e}")))?;
    state::atomic_write(path, text.as_bytes())
}

fn read_manifest(path: &Path) -> Option<Value> {
    let text = fs::read_to_string(path).ok()?;
    serde_json::from_str(&text).ok()
}

fn manifest_str(manifest: Option<&Value>, key: &str) -> Option<String> {
    manifest
        .and_then(|m| m.get(key))
        .and_then(Value::as_str)
        .map(str::to_string)
}

fn first_manifest(dir: &Path, rels: &[&[&str]], yaml: bool) -> Option<Value> {
    rels.iter().find_map(|rel| {
        let mut path = dir.to_path_buf();
        for part in *rel {
            path.push(part);
        }
        if yaml {
            read_yaml(&path)
                .ok()
                .flatten()
                .and_then(|value| serde_json::to_value(value).ok())
        } else {
            read_manifest(&path)
        }
    })
}

fn list_subdirs(dir: &Path) -> Vec<(String, PathBuf)> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out: Vec<(String, PathBuf)> = entries
        .flatten()
        .filter(|e| e.path().is_dir())
        .map(|e| (e.file_name().to_string_lossy().into_owned(), e.path()))
        .collect();
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

// ---------------------------------------------------------------------------
// Claude Code / Kimi Code
// ---------------------------------------------------------------------------

const CLAUDE_MANIFESTS: &[&[&str]] = &[&[".claude-plugin", "plugin.json"]];
const KIMI_MANIFESTS: &[&[&str]] = &[
    &["kimi.plugin.json"],
    &[".kimi-plugin", "plugin.json"],
];

fn claude_plugins(env: &AdapterEnv) -> Result<Vec<AgentPlugin>> {
    let root = adapters::client_root(env, adapters::CLIENT_CLAUDE)?;
    let Some(doc) = read_json(&root.join("plugins").join("installed_plugins.json"))? else {
        return Ok(Vec::new());
    };
    let enabled = read_json(&root.join("settings.json"))?
        .and_then(|settings| settings.get("enabledPlugins").cloned())
        .and_then(|value| value.as_object().cloned())
        .unwrap_or_default();
    let Some(plugins) = doc.get("plugins").and_then(Value::as_object) else {
        return Ok(Vec::new());
    };
    let mut out = Vec::new();
    for (id, records) in plugins {
        let record = records.as_array().and_then(|items| {
            items
                .iter()
                .find(|r| r.get("scope").and_then(Value::as_str) == Some("user"))
                .or_else(|| items.last())
        });
        let install_path = record
            .and_then(|r| r.get("installPath"))
            .and_then(Value::as_str)
            .map(PathBuf::from);
        let manifest = install_path
            .as_deref()
            .and_then(|dir| first_manifest(dir, CLAUDE_MANIFESTS, false));
        out.push(plugin(
            id.clone(),
            manifest_str(manifest.as_ref(), "name")
                .unwrap_or_else(|| id.split('@').next().unwrap_or(id).to_string()),
            record
                .and_then(|r| r.get("version"))
                .and_then(Value::as_str)
                .map(str::to_string)
                .or_else(|| manifest_str(manifest.as_ref(), "version")),
            manifest_str(manifest.as_ref(), "description"),
            enabled.get(id).and_then(Value::as_bool).unwrap_or(false),
        ));
    }
    Ok(out)
}

fn set_claude_enabled(env: &AdapterEnv, id: &str, enabled: bool) -> Result<()> {
    let root = adapters::client_root(env, adapters::CLIENT_CLAUDE)?;
    let installed = read_json(&root.join("plugins").join("installed_plugins.json"))?
        .and_then(|doc| doc.get("plugins").cloned())
        .and_then(|value| value.as_object().cloned())
        .is_some_and(|plugins| plugins.contains_key(id));
    if !installed {
        return Err(msg(format!("plugin not found: {id}")));
    }
    let path = root.join("settings.json");
    let mut doc = read_json(&path)?.unwrap_or_else(|| Value::Object(Map::new()));
    let Some(settings) = doc.as_object_mut() else {
        return Err(msg(format!(
            "settings root must be an object: {}",
            path.display()
        )));
    };
    let entry = settings
        .entry("enabledPlugins".to_string())
        .or_insert_with(|| Value::Object(Map::new()));
    let Some(map) = entry.as_object_mut() else {
        return Err(msg(format!(
            "enabledPlugins must be an object in {}",
            path.display()
        )));
    };
    map.insert(id.to_string(), Value::Bool(enabled));
    write_json(&path, &doc)
}

fn kimi_plugins(env: &AdapterEnv) -> Result<Vec<AgentPlugin>> {
    let root = adapters::client_root(env, adapters::CLIENT_KIMI)?;
    let Some(doc) = read_json(&root.join("plugins").join("installed.json"))? else {
        return Ok(Vec::new());
    };
    let Some(items) = doc.get("plugins").and_then(Value::as_array) else {
        return Ok(Vec::new());
    };
    let mut out = Vec::new();
    for item in items {
        let Some(id) = item.get("id").and_then(Value::as_str) else {
            continue;
        };
        let manifest = item
            .get("root")
            .and_then(Value::as_str)
            .and_then(|dir| first_manifest(Path::new(dir), KIMI_MANIFESTS, false));
        out.push(plugin(
            id.to_string(),
            manifest_str(manifest.as_ref(), "name").unwrap_or_else(|| id.to_string()),
            manifest_str(manifest.as_ref(), "version"),
            manifest_str(manifest.as_ref(), "description"),
            item.get("enabled").and_then(Value::as_bool).unwrap_or(false),
        ));
    }
    Ok(out)
}

fn set_kimi_enabled(env: &AdapterEnv, id: &str, enabled: bool) -> Result<()> {
    let root = adapters::client_root(env, adapters::CLIENT_KIMI)?;
    let path = root.join("plugins").join("installed.json");
    let mut doc = read_json(&path)?.ok_or_else(|| msg(format!("plugin not found: {id}")))?;
    let items = doc
        .get_mut("plugins")
        .and_then(Value::as_array_mut)
        .ok_or_else(|| msg(format!("plugins must be an array in {}", path.display())))?;
    let entry = items
        .iter_mut()
        .find(|item| item.get("id").and_then(Value::as_str) == Some(id))
        .ok_or_else(|| msg(format!("plugin not found: {id}")))?;
    let Some(obj) = entry.as_object_mut() else {
        return Err(msg(format!(
            "invalid plugin entry in {}",
            path.display()
        )));
    };
    obj.insert("enabled".to_string(), Value::Bool(enabled));
    write_json(&path, &doc)
}

// ---------------------------------------------------------------------------
// OpenCode: `plugins` array in opencode.json(c)
// ---------------------------------------------------------------------------

fn opencode_config_path(env: &AdapterEnv) -> Result<PathBuf> {
    let root = adapters::client_root(env, adapters::CLIENT_OPENCODE)?;
    let jsonc = root.join("opencode.jsonc");
    Ok(if jsonc.exists() {
        jsonc
    } else {
        root.join("opencode.json")
    })
}

fn opencode_plugins(env: &AdapterEnv) -> Result<Vec<AgentPlugin>> {
    let path = opencode_config_path(env)?;
    let Some(doc) = read_jsonc(&path)? else {
        return Ok(Vec::new());
    };
    let Some(value) = doc.get("plugins") else {
        return Ok(Vec::new());
    };
    let items = value
        .as_array()
        .ok_or_else(|| msg(format!("plugins must be an array in {}", path.display())))?;
    let mut out = Vec::new();
    for entry in items {
        match entry {
            Value::String(s) => {
                let id = s.trim_start_matches('-').trim();
                if !id.is_empty() {
                    out.push(plugin(id, id, None, None, !s.starts_with('-')));
                }
            }
            Value::Object(obj) => {
                let Some(pkg) = obj.get("package").and_then(Value::as_str) else {
                    continue;
                };
                let enabled = obj
                    .get("options")
                    .and_then(|o| o.get("enabled"))
                    .and_then(Value::as_bool)
                    .unwrap_or(true);
                out.push(plugin(pkg, pkg, None, None, enabled));
            }
            _ => {}
        }
    }
    Ok(out)
}

fn set_opencode_enabled(env: &AdapterEnv, id: &str, enabled: bool) -> Result<()> {
    let path = opencode_config_path(env)?;
    let mut doc = read_jsonc(&path)?;
    let items = doc
        .as_mut()
        .and_then(|d| d.get_mut("plugins"))
        .and_then(Value::as_array_mut)
        .ok_or_else(|| msg(format!("plugin not found: {id}")))?;
    let mut found = false;
    for entry in items.iter_mut() {
        match entry {
            Value::String(s) => {
                if s.trim_start_matches('-').trim() == id {
                    *s = if enabled { id.to_string() } else { format!("-{id}") };
                    found = true;
                    break;
                }
            }
            Value::Object(obj) => {
                if obj.get("package").and_then(Value::as_str) == Some(id) {
                    let options = obj
                        .entry("options".to_string())
                        .or_insert_with(|| Value::Object(Map::new()));
                    if !options.is_object() {
                        *options = Value::Object(Map::new());
                    }
                    if let Some(map) = options.as_object_mut() {
                        map.insert("enabled".to_string(), Value::Bool(enabled));
                    }
                    found = true;
                    break;
                }
            }
            _ => {}
        }
    }
    if !found {
        return Err(msg(format!("plugin not found: {id}")));
    }
    write_json(&path, doc.as_ref().expect("checked above"))
}

// ---------------------------------------------------------------------------
// Gemini CLI: ~/.gemini/extensions/<name>/gemini-extension.json and
// extensions/extension-enablement.json overrides
// ---------------------------------------------------------------------------

fn gemini_root(env: &AdapterEnv) -> Result<PathBuf> {
    Ok(adapters::client_root(env, adapters::CLIENT_GEMINI)?.join("extensions"))
}

fn gemini_normalize(path: &str) -> String {
    let mut result = path.replace('\\', "/");
    if !result.starts_with('/') {
        result.insert(0, '/');
    }
    if !result.ends_with('/') {
        result.push('/');
    }
    result
}

/// Match a Gemini enablement override rule against the global root path `/`.
/// Rules are paths with an optional leading `!` (disable) and trailing `*`
/// (include subdirectories).
fn gemini_rule_matches(rule: &str, current: &str) -> bool {
    let is_disable = rule.starts_with('!');
    let rest = if is_disable { &rule[1..] } else { rule };
    let include_subdirs = rest.ends_with('*');
    let base_raw = if include_subdirs {
        &rest[..rest.len() - 1]
    } else {
        rest
    };
    let base = gemini_normalize(base_raw);
    if include_subdirs {
        current.starts_with(&base)
    } else {
        current == base
    }
}

fn gemini_rule_disables(rule: &str, current: &str) -> Option<bool> {
    if !gemini_rule_matches(rule, current) {
        return None;
    }
    Some(rule.starts_with('!'))
}

fn gemini_enabled(config: &Value, names: &[&str]) -> bool {
    let mut enabled = true;
    for name in names {
        let Some(overrides) = config
            .get(*name)
            .and_then(|e| e.get("overrides"))
            .and_then(Value::as_array)
        else {
            continue;
        };
        for rule in overrides.iter().filter_map(Value::as_str) {
            if let Some(disabled) = gemini_rule_disables(rule, "/") {
                enabled = !disabled;
            }
        }
    }
    enabled
}

fn gemini_plugins(env: &AdapterEnv) -> Result<Vec<AgentPlugin>> {
    let dir = gemini_root(env)?;
    let config = read_json(&dir.join("extension-enablement.json"))?
        .unwrap_or_else(|| Value::Object(Map::new()));
    let mut out = Vec::new();
    for (dir_name, path) in list_subdirs(&dir) {
        let Some(manifest) = read_manifest(&path.join("gemini-extension.json")) else {
            continue;
        };
        let id = manifest_str(Some(&manifest), "name")
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| dir_name.clone());
        let enabled = gemini_enabled(&config, &[id.as_str(), dir_name.as_str()]);
        out.push(plugin(
            id.clone(),
            id,
            manifest_str(Some(&manifest), "version"),
            manifest_str(Some(&manifest), "description"),
            enabled,
        ));
    }
    Ok(out)
}

fn set_gemini_enabled(env: &AdapterEnv, id: &str, enabled: bool) -> Result<()> {
    let dir = gemini_root(env)?;
    let mut found = false;
    for (dir_name, path) in list_subdirs(&dir) {
        let Some(manifest) = read_manifest(&path.join("gemini-extension.json")) else {
            continue;
        };
        let name = manifest_str(Some(&manifest), "name")
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| dir_name.clone());
        if name == id || dir_name == id {
            found = true;
            break;
        }
    }
    if !found {
        return Err(msg(format!("plugin not found: {id}")));
    }
    let path = dir.join("extension-enablement.json");
    let mut doc = read_json(&path)?.unwrap_or_else(|| Value::Object(Map::new()));
    let Some(root) = doc.as_object_mut() else {
        return Err(msg(format!(
            "settings root must be an object: {}",
            path.display()
        )));
    };
    let entry = root
        .entry(id.to_string())
        .or_insert_with(|| serde_json::json!({ "overrides": [] }));
    let Some(entry_obj) = entry.as_object_mut() else {
        return Err(msg(format!(
            "extension entry must be an object in {}",
            path.display()
        )));
    };
    let overrides = entry_obj
        .entry("overrides".to_string())
        .or_insert_with(|| Value::Array(Vec::new()));
    let Some(list) = overrides.as_array_mut() else {
        return Err(msg(format!(
            "overrides must be an array in {}",
            path.display()
        )));
    };
    if enabled {
        list.retain(|rule| {
            !rule
                .as_str()
                .is_some_and(|r| gemini_rule_matches(r, "/"))
        });
    } else {
        let already_disabled = list
            .last()
            .and_then(Value::as_str)
            .and_then(|rule| gemini_rule_disables(rule, "/"))
            == Some(true);
        if !already_disabled {
            list.push(Value::String("!/*".to_string()));
        }
    }
    write_json(&path, &doc)
}

// ---------------------------------------------------------------------------
// Pi: ~/.pi/agent/settings.json `packages` array
// ---------------------------------------------------------------------------

// shortcut: only `packages` are managed; raw `extensions` entries and
// builtin:* resources in settings.json are ignored.
fn pi_settings_path(env: &AdapterEnv) -> Result<PathBuf> {
    Ok(adapters::client_root(env, adapters::CLIENT_PI)?.join("settings.json"))
}

const PI_RESOURCE_KEYS: &[&str] = &["extensions", "skills", "prompts", "themes"];

fn pi_package(entry: &Value) -> Option<(String, bool)> {
    match entry {
        Value::String(s) if !s.trim().is_empty() => Some((s.clone(), true)),
        Value::Object(obj) => {
            let source = obj.get("source").and_then(Value::as_str)?;
            let disabled = PI_RESOURCE_KEYS.iter().all(|key| {
                obj.get(*key)
                    .and_then(Value::as_array)
                    .is_some_and(|items| items.is_empty())
            });
            Some((source.to_string(), !disabled))
        }
        _ => None,
    }
}

fn pi_plugins(env: &AdapterEnv) -> Result<Vec<AgentPlugin>> {
    let path = pi_settings_path(env)?;
    let Some(doc) = read_json(&path)? else {
        return Ok(Vec::new());
    };
    let Some(value) = doc.get("packages") else {
        return Ok(Vec::new());
    };
    let items = value
        .as_array()
        .ok_or_else(|| msg(format!("packages must be an array in {}", path.display())))?;
    let mut out = Vec::new();
    for (source, enabled) in items.iter().filter_map(pi_package) {
        out.push(plugin(source.clone(), source, None, None, enabled));
    }
    Ok(out)
}

fn set_pi_enabled(env: &AdapterEnv, id: &str, enabled: bool) -> Result<()> {
    let path = pi_settings_path(env)?;
    let mut doc = read_json(&path)?.unwrap_or_else(|| Value::Object(Map::new()));
    let Some(root) = doc.as_object_mut() else {
        return Err(msg(format!(
            "settings root must be an object: {}",
            path.display()
        )));
    };
    let packages = root
        .entry("packages".to_string())
        .or_insert_with(|| Value::Array(Vec::new()));
    let Some(items) = packages.as_array_mut() else {
        return Err(msg(format!("packages must be an array in {}", path.display())));
    };
    let mut found = false;
    for entry in items.iter_mut() {
        let Some((source, _)) = pi_package(entry) else {
            continue;
        };
        if source != id {
            continue;
        }
        found = true;
        if enabled {
            if let Value::Object(obj) = entry {
                for key in PI_RESOURCE_KEYS {
                    if obj
                        .get(*key)
                        .and_then(Value::as_array)
                        .is_some_and(|items| items.is_empty())
                    {
                        obj.remove(*key);
                    }
                }
                if obj.len() == 1 && obj.contains_key("source") {
                    *entry = Value::String(source);
                }
            }
        } else if let Value::Object(obj) = entry {
            // shortcut: disabling rewrites resource filters to empty arrays,
            // losing any original filters on this object entry.
            for key in PI_RESOURCE_KEYS {
                obj.insert(key.to_string(), Value::Array(Vec::new()));
            }
        } else {
            let mut obj = Map::new();
            obj.insert("source".to_string(), Value::String(source));
            for key in PI_RESOURCE_KEYS {
                obj.insert(key.to_string(), Value::Array(Vec::new()));
            }
            *entry = Value::Object(obj);
        }
        break;
    }
    if !found {
        return Err(msg(format!("plugin not found: {id}")));
    }
    write_json(&path, &doc)
}

// ---------------------------------------------------------------------------
// Hermes Agent: ~/.hermes/plugins/<name>/plugin.yaml listed in
// config.yaml `plugins.enabled` / `plugins.disabled`
// ---------------------------------------------------------------------------

const HERMES_MANIFESTS: &[&[&str]] = &[&["plugin.yaml"], &["plugin.json"]];

fn hermes_manifest(dir: &Path) -> Option<Value> {
    first_manifest(dir, HERMES_MANIFESTS, true)
}

fn yaml_string_list(value: Option<&serde_yaml::Value>) -> Vec<String> {
    value
        .and_then(serde_yaml::Value::as_sequence)
        .map(|seq| {
            seq.iter()
                .filter_map(serde_yaml::Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

fn yaml_list<'a>(
    map: &'a serde_yaml::Mapping,
    key: &str,
    path: &Path,
) -> Result<Vec<String>> {
    match map.get(serde_yaml::Value::String(key.to_string())) {
        None | Some(serde_yaml::Value::Null) => Ok(Vec::new()),
        Some(serde_yaml::Value::Sequence(_)) => {
            Ok(yaml_string_list(map.get(serde_yaml::Value::String(key.to_string()))))
        }
        Some(_) => Err(msg(format!(
            "plugins.{key} must be a list in {}",
            path.display()
        ))),
    }
}

fn hermes_config_lists(
    config: Option<&serde_yaml::Value>,
    path: &Path,
) -> Result<(Vec<String>, Vec<String>)> {
    let Some(config) = config else {
        return Ok((Vec::new(), Vec::new()));
    };
    let Some(root) = config.as_mapping() else {
        return Err(msg(format!(
            "settings root must be an object: {}",
            path.display()
        )));
    };
    let Some(plugins) = root.get(serde_yaml::Value::String("plugins".to_string())) else {
        return Ok((Vec::new(), Vec::new()));
    };
    let Some(plugins) = plugins.as_mapping() else {
        return Err(msg(format!(
            "plugins must be a mapping in {}",
            path.display()
        )));
    };
    Ok((
        yaml_list(plugins, "enabled", path)?,
        yaml_list(plugins, "disabled", path)?,
    ))
}

fn hermes_plugins(env: &AdapterEnv) -> Result<Vec<AgentPlugin>> {
    let root = adapters::client_root(env, adapters::CLIENT_HERMES)?;
    let config_path = root.join("config.yaml");
    let config = read_yaml(&config_path)?;
    let (enabled_names, disabled_names) = hermes_config_lists(config.as_ref(), &config_path)?;
    let mut out = Vec::new();
    for (id, dir) in list_subdirs(&root.join("plugins")) {
        let Some(manifest) = hermes_manifest(&dir) else {
            continue;
        };
        let name = manifest_str(Some(&manifest), "name").unwrap_or_else(|| id.clone());
        let matches = |list: &[String]| {
            list.iter().any(|item| item == &id || item == &name)
        };
        let enabled = matches(&enabled_names) && !matches(&disabled_names);
        out.push(plugin(
            id,
            name,
            manifest_str(Some(&manifest), "version"),
            manifest_str(Some(&manifest), "description"),
            enabled,
        ));
    }
    Ok(out)
}

fn set_hermes_enabled(env: &AdapterEnv, id: &str, enabled: bool) -> Result<()> {
    let root = adapters::client_root(env, adapters::CLIENT_HERMES)?;
    let plugin_dir = root.join("plugins").join(id);
    let Some(manifest) = hermes_manifest(&plugin_dir) else {
        return Err(msg(format!("plugin not found: {id}")));
    };
    let name = manifest_str(Some(&manifest), "name").unwrap_or_else(|| id.to_string());
    let path = root.join("config.yaml");
    let mut doc = read_yaml(&path)?.unwrap_or_else(|| {
        serde_yaml::Value::Mapping(serde_yaml::Mapping::new())
    });
    let Some(root_map) = doc.as_mapping_mut() else {
        return Err(msg(format!(
            "settings root must be an object: {}",
            path.display()
        )));
    };
    let plugins_key = serde_yaml::Value::String("plugins".to_string());
    let plugins_val = root_map
        .entry(plugins_key)
        .or_insert_with(|| serde_yaml::Value::Mapping(serde_yaml::Mapping::new()));
    let Some(plugins) = plugins_val.as_mapping_mut() else {
        return Err(msg(format!("plugins must be a mapping in {}", path.display())));
    };
    let mut enabled_list = yaml_list(plugins, "enabled", &path)?;
    let mut disabled_list = yaml_list(plugins, "disabled", &path)?;
    let matches = |item: &String| item == id || item == name.as_str();
    if enabled {
        disabled_list.retain(|item| !matches(item));
        if !enabled_list.iter().any(&matches) {
            enabled_list.push(id.to_string());
        }
    } else {
        enabled_list.retain(|item| !matches(item));
        if !disabled_list.iter().any(&matches) {
            disabled_list.push(id.to_string());
        }
    }
    plugins.insert(
        serde_yaml::Value::String("enabled".to_string()),
        serde_yaml::Value::Sequence(
            enabled_list
                .into_iter()
                .map(serde_yaml::Value::String)
                .collect(),
        ),
    );
    plugins.insert(
        serde_yaml::Value::String("disabled".to_string()),
        serde_yaml::Value::Sequence(
            disabled_list
                .into_iter()
                .map(serde_yaml::Value::String)
                .collect(),
        ),
    );
    // shortcut: rewriting config.yaml is a serde_yaml round-trip, so comments
    // and custom formatting are not preserved.
    write_yaml(&path, &doc)
}

// ---------------------------------------------------------------------------
// Oh My Pi: ~/.omp/agent/config.yml `extensions` array gated by
// `disabledExtensions` / `enabledExtensions`
// ---------------------------------------------------------------------------

fn omp_config_path(env: &AdapterEnv) -> Result<PathBuf> {
    let root = adapters::client_root(env, adapters::CLIENT_OMP)?;
    let yml = root.join("config.yml");
    if yml.exists() {
        return Ok(yml);
    }
    let yaml = root.join("config.yaml");
    if yaml.exists() {
        return Ok(yaml);
    }
    Ok(yml)
}

fn omp_extension_id(entry: &serde_yaml::Value) -> Option<String> {
    match entry {
        serde_yaml::Value::String(s) if !s.trim().is_empty() => Some(s.clone()),
        serde_yaml::Value::Mapping(map) => ["source", "path", "src"]
            .iter()
            .find_map(|key| map.get(serde_yaml::Value::String((*key).to_string())))
            .and_then(serde_yaml::Value::as_str)
            .map(str::to_string),
        _ => None,
    }
}

fn omp_plugins(env: &AdapterEnv) -> Result<Vec<AgentPlugin>> {
    let path = omp_config_path(env)?;
    let Some(doc) = read_yaml(&path)? else {
        return Ok(Vec::new());
    };
    let Some(root) = doc.as_mapping() else {
        return Err(msg(format!(
            "settings root must be an object: {}",
            path.display()
        )));
    };
    let extensions = match root.get(serde_yaml::Value::String("extensions".to_string())) {
        None | Some(serde_yaml::Value::Null) => Vec::new(),
        Some(serde_yaml::Value::Sequence(seq)) => seq.clone(),
        Some(_) => {
            return Err(msg(format!("extensions must be an array in {}", path.display())));
        }
    };
    let disabled = yaml_string_list(root.get(serde_yaml::Value::String(
        "disabledExtensions".to_string(),
    )));
    let enabled = yaml_string_list(root.get(serde_yaml::Value::String(
        "enabledExtensions".to_string(),
    )));
    let mut out = Vec::new();
    for entry in &extensions {
        let Some(id) = omp_extension_id(entry) else {
            continue;
        };
        let is_enabled = enabled.iter().any(|e| e == &id) || !disabled.iter().any(|e| e == &id);
        out.push(plugin(id.clone(), id, None, None, is_enabled));
    }
    Ok(out)
}

fn set_omp_enabled(env: &AdapterEnv, id: &str, enabled: bool) -> Result<()> {
    let path = omp_config_path(env)?;
    let mut doc = read_yaml(&path)?.unwrap_or_else(|| {
        serde_yaml::Value::Mapping(serde_yaml::Mapping::new())
    });
    let Some(root) = doc.as_mapping_mut() else {
        return Err(msg(format!(
            "settings root must be an object: {}",
            path.display()
        )));
    };
    let extensions = match root.get(serde_yaml::Value::String("extensions".to_string())) {
        None | Some(serde_yaml::Value::Null) => Vec::new(),
        Some(serde_yaml::Value::Sequence(seq)) => seq.clone(),
        Some(_) => {
            return Err(msg(format!("extensions must be an array in {}", path.display())));
        }
    };
    if !extensions.iter().filter_map(omp_extension_id).any(|ext| ext == id) {
        return Err(msg(format!("plugin not found: {id}")));
    }
    let mut disabled = yaml_string_list(root.get(serde_yaml::Value::String(
        "disabledExtensions".to_string(),
    )));
    let mut enabled_list = yaml_string_list(root.get(serde_yaml::Value::String(
        "enabledExtensions".to_string(),
    )));
    if enabled {
        disabled.retain(|item| item != id);
        enabled_list.retain(|item| item != id);
    } else {
        enabled_list.retain(|item| item != id);
        if !disabled.iter().any(|item| item == id) {
            disabled.push(id.to_string());
        }
    }
    for (key, list) in [
        ("disabledExtensions", disabled),
        ("enabledExtensions", enabled_list),
    ] {
        let value = if list.is_empty() {
            serde_yaml::Value::Sequence(Vec::new())
        } else {
            serde_yaml::Value::Sequence(
                list.into_iter()
                    .map(serde_yaml::Value::String)
                    .collect(),
            )
        };
        root.insert(serde_yaml::Value::String(key.to_string()), value);
    }
    // shortcut: rewriting config.yml is a serde_yaml round-trip, so comments
    // and custom formatting are not preserved.
    write_yaml(&path, &doc)
}

// ---------------------------------------------------------------------------
// ZCode: plugins cached under ~/.zcode/cli/plugins/cache/<market>/<plugin>/<ver>
// with manifests `.zcode-plugin/plugin.json` (or Claude-compatible
// `.claude-plugin/plugin.json`); switches live in ~/.zcode/cli/config.json
// ---------------------------------------------------------------------------

const ZCODE_MANIFESTS: &[&[&str]] = &[
    &[".zcode-plugin", "plugin.json"],
    &[".claude-plugin", "plugin.json"],
];

fn zcode_root(env: &AdapterEnv) -> Result<PathBuf> {
    Ok(adapters::client_root(env, adapters::CLIENT_ZCODE)?)
}

fn version_key(version: &str) -> Vec<u64> {
    version
        .split(|c: char| !c.is_ascii_digit())
        .filter(|part| !part.is_empty())
        .map(|part| part.parse().unwrap_or(0))
        .collect()
}

/// Latest cached version directory of a plugin: `<plugin>/<version>/`.
fn latest_version_dir(plugin_dir: &Path) -> Option<PathBuf> {
    let mut versions: Vec<(Vec<u64>, String, PathBuf)> = list_subdirs(plugin_dir)
        .into_iter()
        .map(|(name, path)| (version_key(&name), name, path))
        .collect();
    versions.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    versions.pop().map(|(_, _, path)| path)
}

fn zcode_plugin_enabled(config: &Value, id: &str) -> bool {
    config
        .get("enabledPlugins")
        .and_then(|map| map.get(id))
        .and_then(Value::as_bool)
        .unwrap_or(true)
}

fn zcode_plugins(env: &AdapterEnv) -> Result<Vec<AgentPlugin>> {
    let root = zcode_root(env)?;
    let config = read_json(&root.join("cli").join("config.json"))?
        .unwrap_or_else(|| Value::Object(Map::new()));
    let cache = root.join("cli").join("plugins").join("cache");
    let mut out = Vec::new();
    for (market, market_dir) in list_subdirs(&cache) {
        for (name, plugin_dir) in list_subdirs(&market_dir) {
            let Some(version_dir) = latest_version_dir(&plugin_dir) else {
                continue;
            };
            let Some(manifest) = first_manifest(&version_dir, ZCODE_MANIFESTS, false) else {
                continue;
            };
            let version = manifest_str(Some(&manifest), "version")
                .or_else(|| version_dir.file_name().map(|s| s.to_string_lossy().into_owned()));
            let id = format!("{name}@{market}");
            let enabled = zcode_plugin_enabled(&config, &id);
            out.push(plugin(
                id,
                manifest_str(Some(&manifest), "name").unwrap_or_else(|| name.clone()),
                version,
                manifest_str(Some(&manifest), "description"),
                enabled,
            ));
        }
    }
    Ok(out)
}

fn set_zcode_enabled(env: &AdapterEnv, id: &str, enabled: bool) -> Result<()> {
    let root = zcode_root(env)?;
    let cache = root.join("cli").join("plugins").join("cache");
    let installed = list_subdirs(&cache).into_iter().any(|(market, market_dir)| {
        list_subdirs(&market_dir)
            .into_iter()
            .any(|(name, _)| format!("{name}@{market}") == id)
    });
    if !installed {
        return Err(msg(format!("plugin not found: {id}")));
    }
    let path = root.join("cli").join("config.json");
    let mut doc = read_json(&path)?.unwrap_or_else(|| Value::Object(Map::new()));
    let Some(settings) = doc.as_object_mut() else {
        return Err(msg(format!(
            "settings root must be an object: {}",
            path.display()
        )));
    };
    let entry = settings
        .entry("enabledPlugins".to_string())
        .or_insert_with(|| Value::Object(Map::new()));
    let Some(map) = entry.as_object_mut() else {
        return Err(msg(format!(
            "enabledPlugins must be an object in {}",
            path.display()
        )));
    };
    map.insert(id.to_string(), Value::Bool(enabled));
    write_json(&path, &doc)
}

// ---------------------------------------------------------------------------
// Public API
// ---------------------------------------------------------------------------

/// Plugins installed for a global agent's client, read live from the client's
/// own plugin registry. Project agents and clients without a known plugin
/// registry report `supported = false`.
pub fn list(env: &AdapterEnv, agent: &Agent) -> Result<AgentPlugins> {
    if agent.scope != AgentScope::Global {
        return Ok(AgentPlugins {
            supported: false,
            plugins: Vec::new(),
        });
    }
    let plugins = match agent.client.as_str() {
        adapters::CLIENT_CLAUDE => claude_plugins(env)?,
        adapters::CLIENT_KIMI => kimi_plugins(env)?,
        adapters::CLIENT_OPENCODE => opencode_plugins(env)?,
        adapters::CLIENT_GEMINI => gemini_plugins(env)?,
        adapters::CLIENT_PI => pi_plugins(env)?,
        adapters::CLIENT_HERMES => hermes_plugins(env)?,
        adapters::CLIENT_OMP => omp_plugins(env)?,
        adapters::CLIENT_ZCODE => zcode_plugins(env)?,
        _ => {
            return Ok(AgentPlugins {
                supported: false,
                plugins: Vec::new(),
            });
        }
    };
    Ok(AgentPlugins {
        supported: true,
        plugins,
    })
}

/// Toggle a plugin's enabled flag in the client's own config, then return the
/// refreshed list.
pub fn set_enabled(
    env: &AdapterEnv,
    agent: &Agent,
    plugin_id: &str,
    enabled: bool,
) -> Result<AgentPlugins> {
    if agent.scope != AgentScope::Global {
        return Err(msg(format!(
            "client does not support plugins: {}",
            agent.client
        )));
    }
    match agent.client.as_str() {
        adapters::CLIENT_CLAUDE => set_claude_enabled(env, plugin_id, enabled)?,
        adapters::CLIENT_KIMI => set_kimi_enabled(env, plugin_id, enabled)?,
        adapters::CLIENT_OPENCODE => set_opencode_enabled(env, plugin_id, enabled)?,
        adapters::CLIENT_GEMINI => set_gemini_enabled(env, plugin_id, enabled)?,
        adapters::CLIENT_PI => set_pi_enabled(env, plugin_id, enabled)?,
        adapters::CLIENT_HERMES => set_hermes_enabled(env, plugin_id, enabled)?,
        adapters::CLIENT_OMP => set_omp_enabled(env, plugin_id, enabled)?,
        adapters::CLIENT_ZCODE => set_zcode_enabled(env, plugin_id, enabled)?,
        other => {
            return Err(msg(format!(
                "client does not support plugins: {other}"
            )));
        }
    }
    tracing::info!("plugin {plugin_id} enabled={enabled} on {}", agent.client);
    list(env, agent)
}
