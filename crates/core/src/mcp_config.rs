//! 各客户端原生 MCP 配置格式：文件布局与条目形状。
//!
//! icydog 把每个 MCP 服务存成统一 JSON 清单（`mcp.toml`）；写入时用 [`render_entry`]
//! 投影成客户端原生格式，读取时用 [`parse_entry`] 归一化。写回只修改托管条目：
//! - JSONC（OpenCode / ZCode）用 CST 局部修改，保留注释与其它字段；
//! - TOML（Codex / Grok）用 toml_edit 保留注释与其它表；
//! - Hermes YAML 只替换顶层 `mcp_servers` 段落；
//! - 解析失败或结构不符时报错，不回退为整文件重写，避免破坏用户配置。

use crate::error::{CoreError, Result};
use crate::state::atomic_write;
use jsonc_parser::ParseOptions;
use jsonc_parser::cst::{CstInputValue, CstObject, CstRootNode};
use serde_json::{Map, Value, json};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntryStyle {
    /// claude-code / kimi-code：清单原样写入。
    Raw,
    /// zcode / oh-my-pi / minimax-code：显式 `type` 加 `enabled: true`。
    TypedEnabled,
    Gemini,
    Pi,
    Antigravity,
    Dsh,
    OpenCode,
    Hermes,
    Codex,
    Grok,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileKind {
    JsonMcpServers,
    OpenCodeJson,
    ZCodeJson,
    TomlMcpServers,
    HermesYaml,
    DshProfiles,
    /// One physical patch file. Cleanup must never fan a deletion out to
    /// profiles in which the same server name may refer to another command.
    DshProfile,
}

#[derive(Debug, Clone)]
pub struct NativeMcp {
    pub path: PathBuf,
    pub kind: FileKind,
    pub style: EntryStyle,
}

fn msg(text: impl Into<String>) -> CoreError {
    CoreError::msg(text.into())
}

fn write_file(path: &Path, bytes: &[u8]) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    atomic_write(path, bytes)
}

fn read_text(path: &Path) -> Result<String> {
    let text = fs::read_to_string(path)?;
    Ok(text
        .strip_prefix('\u{feff}')
        .map(str::to_owned)
        .unwrap_or(text))
}

// ============================================================================
// Read / write native entries
// ============================================================================

pub fn read_entries(target: &NativeMcp) -> Result<Option<Map<String, Value>>> {
    match target.kind {
        FileKind::JsonMcpServers => {
            let path = &target.path;
            let Some(doc) = read_json_doc(path)? else {
                return Ok(None);
            };
            Ok(Some(json_servers_of(&doc, path)?))
        }
        FileKind::OpenCodeJson => {
            let path = &target.path;
            let Some(doc) = read_jsonc_value(path)? else {
                return Ok(None);
            };
            Ok(Some(opencode_entries(&doc, path)?))
        }
        FileKind::ZCodeJson => {
            let path = &target.path;
            let Some(doc) = read_json_doc(path)? else {
                return Ok(None);
            };
            match doc.get("mcp") {
                None | Some(Value::Null) => Ok(Some(Map::new())),
                Some(Value::Object(mcp)) => match mcp.get("servers") {
                    None | Some(Value::Null) => Ok(Some(Map::new())),
                    Some(Value::Object(servers)) => Ok(Some(servers.clone())),
                    Some(_) => Err(msg(format!(
                        "mcp.servers must be an object in {}",
                        path.display()
                    ))),
                },
                Some(_) => Err(msg(format!("mcp must be an object in {}", path.display()))),
            }
        }
        FileKind::TomlMcpServers => read_toml_entries(&target.path),
        FileKind::HermesYaml => read_hermes_entries(&target.path),
        FileKind::DshProfiles | FileKind::DshProfile => dsh_read_entries(target),
    }
}

/// 写回原生 MCP 配置。`old` 是修改前的条目快照，`new` 是完整条目表（含未托管条目）。
/// 只有相对 `old` 变化或删除的 key 会被改动；DSH 等跨文件客户端按 key 差异分发。
pub fn write_entries(
    target: &NativeMcp,
    old: Option<&Map<String, Value>>,
    new: &Map<String, Value>,
) -> Result<()> {
    match target.kind {
        FileKind::JsonMcpServers => write_json_servers(&target.path, new),
        FileKind::OpenCodeJson => write_opencode(&target.path, old, new),
        FileKind::ZCodeJson => write_zcode(&target.path, old, new),
        FileKind::TomlMcpServers => write_toml_entries(&target.path, old, new),
        FileKind::HermesYaml => write_hermes_entries(&target.path, new),
        FileKind::DshProfiles | FileKind::DshProfile => dsh_write_entries(target, old, new),
    }
}

// ============================================================================
// JSON `{"mcpServers": {...}}`
// ============================================================================

fn read_json_doc(path: &Path) -> Result<Option<Value>> {
    if !path.exists() {
        return Ok(None);
    }
    let text = read_text(path)?;
    if text.trim().is_empty() {
        return Ok(Some(Value::Object(Map::new())));
    }
    let value: Value = serde_json::from_str(&text)
        .map_err(|e| msg(format!("invalid JSON in {}: {e}", path.display())))?;
    if !value.is_object() {
        return Err(msg(format!(
            "MCP config root must be an object: {}",
            path.display()
        )));
    }
    Ok(Some(value))
}

fn json_servers_of(doc: &Value, path: &Path) -> Result<Map<String, Value>> {
    match doc.get("mcpServers") {
        None => Ok(Map::new()),
        Some(Value::Object(map)) => Ok(map.clone()),
        Some(_) => Err(msg(format!(
            "mcpServers must be an object in {}",
            path.display()
        ))),
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum SectionStatus {
    Missing,
    MissingServers,
    Present,
}

/// Only valid documents are evidence of an absent section. Nulls, malformed
/// objects and unreadable files must not turn into ownership records.
pub(crate) fn section_status(path: &Path, kind: FileKind) -> Option<SectionStatus> {
    use SectionStatus::*;
    let present = |exists| if exists { Present } else { Missing };
    match kind {
        FileKind::JsonMcpServers | FileKind::OpenCodeJson | FileKind::ZCodeJson => {
            let doc = if kind == FileKind::OpenCodeJson {
                read_jsonc_value(path)
            } else {
                read_json_doc(path)
            }
            .ok()??;
            let key = if kind == FileKind::JsonMcpServers {
                "mcpServers"
            } else {
                "mcp"
            };
            let Some(mcp) = doc.get(key) else {
                return Some(Missing);
            };
            let mcp = mcp.as_object()?;
            if kind == FileKind::ZCodeJson {
                let Some(servers) = mcp.get("servers") else {
                    return Some(MissingServers);
                };
                servers.as_object()?;
            }
            Some(Present)
        }
        FileKind::TomlMcpServers => {
            let text = read_text(path).ok()?;
            let doc = toml_edit::Document::parse(&text).ok()?;
            Some(present(doc.contains_key("mcp_servers")))
        }
        FileKind::HermesYaml => {
            let text = read_text(path).ok()?;
            if text.trim().is_empty() {
                return Some(Missing);
            }
            let doc: serde_yaml::Value = serde_yaml::from_str(&text).ok()?;
            Some(present(doc.as_mapping()?.contains_key("mcp_servers")))
        }
        FileKind::DshProfiles | FileKind::DshProfile => None, // A sequence of patches, not a keyed section.
    }
}

fn remove_empty_json_property(parent: &CstObject, key: &str) -> Option<()> {
    let prop = parent.get(key)?;
    if !prop.object_value()?.properties().is_empty() {
        return None;
    }
    prop.remove();
    // Reject duplicate keys instead of exposing a second value.
    parent.get(key).is_none().then_some(())
}

fn without_empty_section(raw: &str, kind: FileKind, own_parent: bool) -> Option<String> {
    match kind {
        FileKind::JsonMcpServers | FileKind::OpenCodeJson | FileKind::ZCodeJson => {
            let root = CstRootNode::parse(raw, &ParseOptions::default()).ok()?;
            let obj = root.object_value()?;
            if kind == FileKind::ZCodeJson {
                let mcp = obj.object_value("mcp")?;
                remove_empty_json_property(&mcp, "servers")?;
                if own_parent && mcp.properties().is_empty() {
                    remove_empty_json_property(&obj, "mcp")?;
                }
            } else {
                let key = if kind == FileKind::JsonMcpServers {
                    "mcpServers"
                } else {
                    "mcp"
                };
                remove_empty_json_property(&obj, key)?;
            }
            let out = root.to_string();
            // CST removal can consume adjacent comments. An empty property
            // and its separator contain no slash, so reject any such change.
            if raw.matches('/').count() != out.matches('/').count() {
                return None;
            }
            if kind != FileKind::OpenCodeJson {
                serde_json::from_str::<Value>(&out).ok()?;
            }
            Some(out)
        }
        FileKind::TomlMcpServers => {
            let doc = toml_edit::Document::parse(raw).ok()?;
            let table = doc.get("mcp_servers")?.as_table()?;
            if !table.is_empty() {
                return None;
            }
            remove_header(raw, table.span()?.start, "[mcp_servers]")
        }
        FileKind::HermesYaml => {
            let doc: serde_yaml::Value = serde_yaml::from_str(raw).ok()?;
            if !doc.get("mcp_servers")?.as_mapping()?.is_empty() {
                return None;
            }
            remove_header(
                raw,
                find_yaml_section(raw, "mcp_servers")?.0,
                "mcp_servers: {}",
            )
        }
        FileKind::DshProfiles | FileKind::DshProfile => None,
    }
}

// Remove exactly one generated line, preserving preceding and following
// comments. An edited header, including a trailing comment, stays intact.
fn remove_header(raw: &str, start: usize, header: &str) -> Option<String> {
    let line = raw.get(start..)?.split_inclusive('\n').next()?;
    if line.trim_end() != header {
        return None;
    }
    let mut out = raw.to_owned();
    out.replace_range(start..start + line.len(), "");
    Some(out)
}

pub(crate) fn remove_empty_section(path: &Path, kind: FileKind, own_parent: bool) -> Result<()> {
    let bytes = fs::read(path)?;
    let Ok(raw) = std::str::from_utf8(&bytes) else {
        return Ok(());
    };
    let body = raw.trim_start_matches('\u{feff}');
    if let Some(out) = without_empty_section(body, kind, own_parent) {
        let mut data = bytes[..raw.len() - body.len()].to_vec();
        data.extend_from_slice(out.as_bytes());
        atomic_write(path, &data)?;
    }
    Ok(())
}

/// Remove a JSON MCP file that only contains an empty `mcpServers` object.
pub fn prune_empty_json_servers(path: &Path) -> Result<()> {
    let Some(doc) = read_json_doc(path)? else {
        return Ok(());
    };
    let Some(obj) = doc.as_object() else {
        return Ok(());
    };
    if obj.len() == 1
        && obj
            .get("mcpServers")
            .and_then(Value::as_object)
            .is_some_and(Map::is_empty)
        && path.exists()
    {
        fs::remove_file(path)?;
    }
    Ok(())
}

fn write_json_servers(path: &Path, new: &Map<String, Value>) -> Result<()> {
    let mut doc = read_json_doc(path)?.unwrap_or_else(|| Value::Object(Map::new()));
    let obj = doc.as_object_mut().expect("read_json_doc checks object roots");
    if new.is_empty() && !obj.contains_key("mcpServers") {
        return Ok(());
    }
    obj.insert("mcpServers".into(), Value::Object(new.clone()));
    let text = serde_json::to_string_pretty(&doc)? + "\n";
    write_file(path, text.as_bytes())
}

// ============================================================================
// JSON / JSONC helpers
// ============================================================================

fn read_jsonc_value(path: &Path) -> Result<Option<Value>> {
    if !path.exists() {
        return Ok(None);
    }
    let text = read_text(path)?;
    if text.trim().is_empty() {
        return Ok(Some(Value::Object(Map::new())));
    }
    let value: Value = jsonc_parser::parse_to_serde_value(&text, &ParseOptions::default())
        .map_err(|e| msg(format!("invalid JSON in {}: {e}", path.display())))?;
    if !value.is_object() {
        return Err(msg(format!(
            "MCP config root must be an object: {}",
            path.display()
        )));
    }
    Ok(Some(value))
}

fn parse_cst(path: &Path, text: &str) -> Result<CstRootNode> {
    CstRootNode::parse(text, &ParseOptions::default())
        .map_err(|e| msg(format!("invalid JSON in {}: {e}", path.display())))
}

fn root_object<'a>(path: &Path, root: &'a CstRootNode) -> Result<CstObject> {
    if let Some(node) = root.value()
        && node.as_object().is_none()
    {
        return Err(msg(format!(
            "MCP config root must be an object: {}",
            path.display()
        )));
    }
    Ok(root.object_value_or_set())
}

fn cst_apply_entries(
    obj: &CstObject,
    old: Option<&Map<String, Value>>,
    new: &Map<String, Value>,
) {
    if let Some(old) = old {
        for key in old.keys() {
            if !new.contains_key(key)
                && let Some(prop) = obj.get(key)
            {
                prop.remove();
            }
        }
    }
    for (key, value) in new {
        if old.and_then(|o| o.get(key)) == Some(value) {
            continue;
        }
        match obj.get(key) {
            Some(prop) => prop.set_value(to_cst(value)),
            None => {
                obj.append(key, to_cst(value));
            }
        }
    }
}

fn to_cst(value: &Value) -> CstInputValue {
    match value {
        Value::Null => CstInputValue::Null,
        Value::Bool(b) => CstInputValue::Bool(*b),
        Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                CstInputValue::from(i)
            } else if let Some(u) = n.as_u64() {
                CstInputValue::from(u)
            } else {
                CstInputValue::from(n.as_f64().unwrap_or(0.0))
            }
        }
        Value::String(s) => CstInputValue::String(s.clone()),
        Value::Array(items) => CstInputValue::Array(items.iter().map(to_cst).collect()),
        Value::Object(map) => CstInputValue::Object(
            map.iter()
                .map(|(key, value)| (key.clone(), to_cst(value)))
                .collect(),
        ),
    }
}

fn is_mcp_reserved_key(key: &str, value: &Value) -> bool {
    (key == "servers" || key == "timeout")
        && !value
            .get("type")
            .and_then(Value::as_str)
            .is_some_and(|t| t == "local" || t == "remote")
}

fn opencode_entries(doc: &Value, path: &Path) -> Result<Map<String, Value>> {
    let Some(mcp) = doc.get("mcp") else {
        return Ok(Map::new());
    };
    let Some(mcp_obj) = mcp.as_object() else {
        return Err(msg(format!("mcp must be an object in {}", path.display())));
    };
    let mut entries = Map::new();
    for (key, value) in mcp_obj {
        if !is_mcp_reserved_key(key, value) {
            entries.insert(key.clone(), value.clone());
        }
    }
    if let Some(servers) = mcp_obj
        .get("servers")
        .filter(|value| is_mcp_reserved_key("servers", value))
        .and_then(Value::as_object)
    {
        for (key, value) in servers {
            // v2 entries omit `enabled` for enabled servers; normalize so status
            // comparison sees the same shape the writer renders.
            let mut value = value.clone();
            if let Some(obj) = value.as_object_mut() {
                obj.entry("enabled").or_insert(Value::Bool(true));
            }
            entries.insert(key.clone(), value);
        }
    }
    Ok(entries)
}

fn write_opencode(
    path: &Path,
    old: Option<&Map<String, Value>>,
    new: &Map<String, Value>,
) -> Result<()> {
    let raw = if path.exists() { read_text(path)? } else { String::new() };
    let root = parse_cst(path, &raw)?;
    let root_obj = root_object(path, &root)?;
    let mcp_obj = match root_obj.get("mcp") {
        Some(prop) => match prop.value().and_then(|node| node.as_object()) {
            Some(obj) => obj,
            None => return Err(msg(format!("mcp must be an object in {}", path.display()))),
        },
        None => root_obj.object_value_or_set("mcp"),
    };
    let v2 = mcp_obj
        .get("servers")
        .and_then(|prop| prop.value())
        .and_then(|node| node.to_serde_value())
        .is_some_and(|value| is_mcp_reserved_key("servers", &value));
    if v2 {
        let servers = mcp_obj.object_value_or_set("servers");
        if let Some(old) = old {
            for key in old.keys() {
                if new.contains_key(key) {
                    continue;
                }
                if let Some(prop) = servers.get(key) {
                    prop.remove();
                }
                if let Some(prop) = mcp_obj.get(key).filter(|_| !is_reserved_name(key)) {
                    prop.remove();
                }
            }
        }
        for (key, value) in new {
            if old.and_then(|o| o.get(key)) == Some(value) {
                continue;
            }
            // v2 uses `disabled`; an enabled entry needs no flag.
            let mut stored = value.clone();
            if let Some(obj) = stored.as_object_mut()
                && obj.get("enabled") == Some(&Value::Bool(true))
            {
                obj.remove("enabled");
            }
            if !is_reserved_name(key)
                && let Some(prop) = mcp_obj.get(key)
            {
                prop.remove();
            }
            match servers.get(key) {
                Some(prop) => prop.set_value(to_cst(&stored)),
                None => {
                    servers.append(key, to_cst(&stored));
                }
            }
        }
    } else {
        cst_apply_entries(&mcp_obj, old, new);
    }
    write_file(path, root.to_string().as_bytes())
}

fn is_reserved_name(key: &str) -> bool {
    key == "servers" || key == "timeout"
}

fn write_zcode(
    path: &Path,
    old: Option<&Map<String, Value>>,
    new: &Map<String, Value>,
) -> Result<()> {
    let raw = if path.exists() { read_text(path)? } else { String::new() };
    let root = parse_cst(path, &raw)?;
    let root_obj = root_object(path, &root)?;
    let mcp_obj = match root_obj.get("mcp") {
        Some(prop) => match prop.value().and_then(|node| node.as_object()) {
            Some(obj) => obj,
            None => return Err(msg(format!("mcp must be an object in {}", path.display()))),
        },
        None => root_obj.object_value_or_set("mcp"),
    };
    let servers = match mcp_obj.get("servers") {
        Some(prop) => match prop.value().and_then(|node| node.as_object()) {
            Some(obj) => obj,
            None => {
                return Err(msg(format!(
                    "mcp.servers must be an object in {}",
                    path.display()
                )));
            }
        },
        None => mcp_obj.object_value_or_set("servers"),
    };
    cst_apply_entries(&servers, old, new);
    write_file(path, root.to_string().as_bytes())
}

// ============================================================================
// TOML `[mcp_servers]` (Codex, Grok Build)
// ============================================================================

fn toml_to_json(value: &toml::Value) -> Value {
    match value {
        toml::Value::String(s) => Value::String(s.clone()),
        toml::Value::Integer(i) => Value::from(*i),
        toml::Value::Float(f) => serde_json::Number::from_f64(*f)
            .map(Value::Number)
            .unwrap_or(Value::Null),
        toml::Value::Boolean(b) => Value::Bool(*b),
        toml::Value::Datetime(d) => Value::String(d.to_string()),
        toml::Value::Array(items) => Value::Array(items.iter().map(toml_to_json).collect()),
        toml::Value::Table(table) => Value::Object(
            table
                .iter()
                .map(|(key, value)| (key.clone(), toml_to_json(value)))
                .collect(),
        ),
    }
}

fn read_toml_entries(path: &Path) -> Result<Option<Map<String, Value>>> {
    if !path.exists() {
        return Ok(None);
    }
    let text = read_text(path)?;
    if text.trim().is_empty() {
        return Ok(Some(Map::new()));
    }
    let root: toml::Value = toml::from_str(&text)
        .map_err(|e| msg(format!("invalid TOML in {}: {e}", path.display())))?;
    let Some(table) = root.as_table() else {
        return Ok(Some(Map::new()));
    };
    match table.get("mcp_servers") {
        None => Ok(Some(Map::new())),
        Some(toml::Value::Table(servers)) => Ok(Some(
            servers
                .iter()
                .map(|(key, value)| (key.clone(), toml_to_json(value)))
                .collect(),
        )),
        Some(_) => Err(msg(format!(
            "mcp_servers must be a table in {}",
            path.display()
        ))),
    }
}

fn toml_entry_item(value: &Value) -> Result<toml_edit::Item> {
    let toml_value = toml::Value::try_from(value)
        .map_err(|e| msg(format!("cannot convert MCP entry to TOML: {e}")))?;
    let text = toml::to_string(&toml_value)
        .map_err(|e| msg(format!("cannot convert MCP entry to TOML: {e}")))?;
    let doc: toml_edit::DocumentMut = text
        .parse()
        .map_err(|e| msg(format!("cannot convert MCP entry to TOML: {e}")))?;
    Ok(toml_edit::Item::Table(doc.as_table().clone()))
}

fn write_toml_entries(
    path: &Path,
    old: Option<&Map<String, Value>>,
    new: &Map<String, Value>,
) -> Result<()> {
    let raw = if path.exists() { read_text(path)? } else { String::new() };
    let mut doc: toml_edit::DocumentMut = if raw.trim().is_empty() {
        toml_edit::DocumentMut::new()
    } else {
        raw.parse()
            .map_err(|e| msg(format!("invalid TOML in {}: {e}", path.display())))?
    };
    match doc.get("mcp_servers") {
        None => {
            doc["mcp_servers"] = toml_edit::Item::Table(toml_edit::Table::new());
        }
        Some(item) if !item.is_table() => {
            return Err(msg(format!(
                "mcp_servers must be a table in {}",
                path.display()
            )));
        }
        Some(_) => {}
    }
    let servers = doc["mcp_servers"]
        .as_table_mut()
        .ok_or_else(|| msg(format!("mcp_servers must be a table in {}", path.display())))?;
    if let Some(old) = old {
        for key in old.keys() {
            if !new.contains_key(key) {
                servers.remove(key);
            }
        }
    }
    for (key, value) in new {
        if old.and_then(|o| o.get(key)) == Some(value) {
            continue;
        }
        servers.insert(key, toml_entry_item(value)?);
    }
    write_file(path, doc.to_string().as_bytes())
}

// ============================================================================
// Hermes YAML `mcp_servers`
// ============================================================================

fn read_hermes_entries(path: &Path) -> Result<Option<Map<String, Value>>> {
    if !path.exists() {
        return Ok(None);
    }
    let text = read_text(path)?;
    if text.trim().is_empty() {
        return Ok(Some(Map::new()));
    }
    let yaml: serde_yaml::Value = serde_yaml::from_str(&text)
        .map_err(|e| msg(format!("invalid YAML in {}: {e}", path.display())))?;
    let doc: Value = serde_json::to_value(&yaml)
        .map_err(|e| msg(format!("invalid YAML in {}: {e}", path.display())))?;
    match doc.get("mcp_servers") {
        None | Some(Value::Null) => Ok(Some(Map::new())),
        Some(Value::Object(map)) => Ok(Some(map.clone())),
        Some(_) => Err(msg(format!(
            "mcp_servers must be a mapping in {}",
            path.display()
        ))),
    }
}

fn is_top_level_yaml_key(line: &str) -> bool {
    let Some(first) = line.as_bytes().first() else {
        return false;
    };
    if matches!(first, b' ' | b'\t' | b'#' | b'-') {
        return false;
    }
    line.find(':').is_some_and(|colon| {
        let after = &line[colon + 1..];
        after.is_empty() || after.starts_with([' ', '\t', '\r', '\n'])
    })
}

fn find_yaml_section(raw: &str, key: &str) -> Option<(usize, usize)> {
    let target = format!("{key}:");
    let mut start = None;
    let mut offset = 0;
    for line in raw.split('\n') {
        if start.is_none() && is_top_level_yaml_key(line) && line.starts_with(&target) {
            let after = &line[target.len()..];
            if after.is_empty() || after.starts_with([' ', '\t', '\r']) {
                start = Some(offset);
            }
        } else if start.is_some() && is_top_level_yaml_key(line) {
            return Some((start.unwrap(), offset));
        }
        offset += line.len() + 1;
    }
    start.map(|s| (s, raw.len()))
}

/// Replace the top-level `mcp_servers` section in place so comments and other
/// sections of `config.yaml` stay untouched.
fn write_hermes_entries(path: &Path, new: &Map<String, Value>) -> Result<()> {
    let raw = if path.exists() { read_text(path)? } else { String::new() };
    if !raw.trim().is_empty() {
        serde_yaml::from_str::<serde_yaml::Value>(&raw)
            .map_err(|e| msg(format!("invalid YAML in {}: {e}", path.display())))?;
    }
    let value = serde_yaml::to_value(Value::Object(new.clone()))
        .map_err(|e| msg(format!("failed to write YAML: {e}")))?;
    let mut section = serde_yaml::Mapping::new();
    section.insert(serde_yaml::Value::String("mcp_servers".into()), value);
    let serialized = serde_yaml::to_string(&serde_yaml::Value::Mapping(section))
        .map_err(|e| msg(format!("failed to write YAML: {e}")))?;
    let text = match find_yaml_section(&raw, "mcp_servers") {
        Some((start, end)) => {
            let mut text = String::with_capacity(raw.len());
            text.push_str(&raw[..start]);
            text.push_str(&serialized);
            text.push_str(&raw[end..]);
            text
        }
        None => {
            let mut text = raw;
            if !text.is_empty() && !text.ends_with('\n') {
                text.push('\n');
            }
            text.push_str(&serialized);
            text
        }
    };
    write_file(path, text.as_bytes())
}

// ============================================================================
// DeepSeek Harness profile patches (`profiles/<name>/cordis.patch.yml`)
// ============================================================================

const DSH_MCP_PLUGIN: &str = "@deepseek-ai/dsh-mcp-client";

fn dsh_root(path: &Path) -> Option<&Path> {
    // <root>/profiles/web/cordis.patch.yml
    let profiles = path.parent()?.parent()?;
    (profiles.file_name()? == "profiles").then(|| profiles.parent())?
}

fn dsh_profile_paths(root: &Path) -> Vec<PathBuf> {
    let profile = |name: &str| root.join("profiles").join(name).join("cordis.patch.yml");
    let mut paths = vec![profile("web"), profile("desktop")];
    for name in ["headless", "acp"] {
        let path = profile(name);
        if path.exists() {
            paths.push(path);
        }
    }
    paths
}

/// Each target has independent ownership and conflict checks during cleanup.
pub(crate) fn cleanup_targets(target: &NativeMcp) -> Vec<NativeMcp> {
    if target.kind != FileKind::DshProfiles {
        return vec![target.clone()];
    }
    let Some(root) = dsh_root(&target.path) else {
        return vec![target.clone()];
    };
    dsh_profile_paths(root)
        .into_iter()
        .map(|path| NativeMcp {
            path,
            kind: FileKind::DshProfile,
            style: target.style,
        })
        .collect()
}

/// State stores a single original per server and client. Only adopt if that
/// record would recreate the original on every profile touched by apply.
pub(crate) fn can_adopt_entry(target: &NativeMcp, key: &str, raw: &Value) -> Result<bool> {
    if target.kind != FileKind::DshProfiles {
        return Ok(true);
    }
    let managed = crate::adapters::mcp_key_for(key);
    for profile in cleanup_targets(target) {
        let Some(entries) = dsh_read_path(&profile.path)? else {
            return Ok(false);
        };
        if dsh_servers(&entries)?.get(key) != Some(raw)
            || dsh_find_key(&entries, &managed).is_some()
            || !dsh_reproducible(&entries, key, raw)?
        {
            return Ok(false);
        }
    }
    Ok(true)
}

fn dsh_authoritative_path(root: &Path) -> PathBuf {
    for name in ["web", "desktop"] {
        let path = root.join("profiles").join(name).join("cordis.patch.yml");
        if path.exists() {
            return path;
        }
    }
    root.join("profiles").join("web").join("cordis.patch.yml")
}

fn dsh_read_path(path: &Path) -> Result<Option<Vec<serde_yaml::Value>>> {
    if !path.exists() {
        return Ok(None);
    }
    let text = read_text(path)?;
    if text.trim().is_empty() {
        return Ok(Some(Vec::new()));
    }
    let value: serde_yaml::Value = serde_yaml::from_str(&text)
        .map_err(|e| msg(format!("invalid YAML in {}: {e}", path.display())))?;
    match value {
        serde_yaml::Value::Null => Ok(Some(Vec::new())),
        serde_yaml::Value::Sequence(items) => Ok(Some(items)),
        _ => Err(msg(format!(
            "DeepSeek Harness profile must be a YAML sequence: {}",
            path.display()
        ))),
    }
}

fn dsh_is_mcp_plugin(entry: &serde_yaml::Value, key: &str) -> bool {
    entry["name"].as_str() == Some(DSH_MCP_PLUGIN)
        && entry["config"]["serverName"].as_str() == Some(key)
}

fn dsh_find_key(entries: &[serde_yaml::Value], key: &str) -> Option<(usize, Option<usize>)> {
    for (i, patch) in entries.iter().enumerate() {
        if dsh_is_mcp_plugin(patch, key) {
            return Some((i, None));
        }
        if let Some(insert) = patch["insert"].as_sequence() {
            for (j, item) in insert.iter().enumerate() {
                if dsh_is_mcp_plugin(item, key) {
                    return Some((i, Some(j)));
                }
            }
        }
    }
    None
}

fn dsh_plugin_entries(entries: &[serde_yaml::Value]) -> Vec<&serde_yaml::Value> {
    let mut out = Vec::new();
    for patch in entries {
        if patch["name"].as_str() == Some(DSH_MCP_PLUGIN) {
            out.push(patch);
        }
        if let Some(insert) = patch["insert"].as_sequence() {
            for item in insert {
                if item["name"].as_str() == Some(DSH_MCP_PLUGIN) {
                    out.push(item);
                }
            }
        }
    }
    out
}

fn dsh_read_entries(target: &NativeMcp) -> Result<Option<Map<String, Value>>> {
    let path = if target.kind == FileKind::DshProfile {
        target.path.clone()
    } else {
        let Some(root) = dsh_root(&target.path) else {
            return Ok(None);
        };
        dsh_authoritative_path(root)
    };
    dsh_read_path(&path)?.as_deref().map(dsh_servers).transpose()
}

fn dsh_servers(entries: &[serde_yaml::Value]) -> Result<Map<String, Value>> {
    let mut out = Map::new();
    for entry in dsh_plugin_entries(entries) {
        let config = entry["config"].as_mapping();
        let Some(config) = config else { continue };
        let Some(name) = config
            .get(serde_yaml::Value::String("serverName".into()))
            .and_then(serde_yaml::Value::as_str)
        else {
            continue;
        };
        let mut config = config.clone();
        config.remove(serde_yaml::Value::String("serverName".into()));
        let transport = config
            .remove(serde_yaml::Value::String("transport".into()))
            .and_then(|value| value.as_str().map(str::to_owned));
        let Ok(Value::Object(mut native)) = serde_json::to_value(serde_yaml::Value::Mapping(config))
        else {
            continue;
        };
        let typ = match transport.as_deref() {
            Some("streamable-http") => "http",
            Some("sse") => "sse",
            Some(_) => "stdio",
            None if native.contains_key("url") => "http",
            None => "stdio",
        };
        native.insert("type".into(), Value::String(typ.into()));
        if out.insert(name.to_string(), Value::Object(native)).is_some() {
            return Err(msg(format!(
                "duplicate DeepSeek Harness MCP server: {name}"
            )));
        }
    }
    Ok(out)
}

fn dsh_remove_at(entries: &mut Vec<serde_yaml::Value>, i: usize, j: Option<usize>) {
    match j {
        Some(j) => {
            let mut empty = false;
            if let Some(insert) = entries[i]
                .as_mapping_mut()
                .and_then(|map| map.get_mut(serde_yaml::Value::String("insert".into())))
                .and_then(serde_yaml::Value::as_sequence_mut)
            {
                insert.remove(j);
                empty = insert.is_empty();
            }
            if empty {
                entries.remove(i);
            }
        }
        None => {
            entries.remove(i);
        }
    }
}

fn dsh_upsert(entries: &mut Vec<serde_yaml::Value>, key: &str, spec: &Value) -> Result<()> {
    let loc = dsh_find_key(entries, key);
    let existing_id = loc.and_then(|(i, j)| {
        let entry = match j {
            Some(j) => &entries[i]["insert"][j],
            None => &entries[i],
        };
        entry["id"].as_str().map(str::to_owned)
    });
    if existing_id.is_none()
        && dsh_plugin_entries(entries)
            .iter()
            .any(|entry| entry["id"].as_str() == Some(format!("icydog-mcp-{key}").as_str()))
    {
        return Err(msg(format!(
            "DeepSeek Harness plugin id is already in use: icydog-mcp-{key}"
        )));
    }
    let plugin_id = existing_id.unwrap_or_else(|| format!("icydog-mcp-{key}"));
    let mut config = serde_yaml::Mapping::new();
    config.insert(
        serde_yaml::Value::String("serverName".into()),
        serde_yaml::Value::String(key.into()),
    );
    let transport = if transport_type(spec) == "http" || spec.get("url").is_some() {
        "streamable-http"
    } else {
        "stdio"
    };
    config.insert(
        serde_yaml::Value::String("transport".into()),
        serde_yaml::Value::String(transport.into()),
    );
    if let Some(obj) = spec.as_object() {
        for (k, v) in obj {
            if k == "type" || k == "transport" {
                continue;
            }
            let value = serde_yaml::to_value(v)
                .map_err(|e| msg(format!("failed to convert MCP entry to YAML: {e}")))?;
            config.insert(serde_yaml::Value::String(k.clone()), value);
        }
    }
    match loc {
        Some((i, j)) => {
            let entry = match j {
                Some(j) => &mut entries[i]["insert"][j],
                None => &mut entries[i],
            };
            let map = entry
                .as_mapping_mut()
                .ok_or_else(|| msg("Invalid DeepSeek Harness MCP configuration"))?;
            map.remove(serde_yaml::Value::String("disabled".into()));
            map.insert(
                serde_yaml::Value::String("id".into()),
                serde_yaml::Value::String(plugin_id),
            );
            map.insert(
                serde_yaml::Value::String("name".into()),
                serde_yaml::Value::String(DSH_MCP_PLUGIN.into()),
            );
            let mut merged = map
                .get(serde_yaml::Value::String("config".into()))
                .and_then(serde_yaml::Value::as_mapping)
                .cloned()
                .unwrap_or_default();
            for field in ["command", "args", "env", "cwd", "url", "headers"] {
                merged.remove(serde_yaml::Value::String(field.into()));
            }
            for (k, v) in config {
                merged.insert(k, v);
            }
            map.insert(
                serde_yaml::Value::String("config".into()),
                serde_yaml::Value::Mapping(merged),
            );
        }
        None => {
            let mut entry = serde_yaml::Mapping::new();
            entry.insert(
                serde_yaml::Value::String("id".into()),
                serde_yaml::Value::String(plugin_id),
            );
            entry.insert(
                serde_yaml::Value::String("name".into()),
                serde_yaml::Value::String(DSH_MCP_PLUGIN.into()),
            );
            entry.insert(
                serde_yaml::Value::String("config".into()),
                serde_yaml::Value::Mapping(config),
            );
            let mut patch = serde_yaml::Mapping::new();
            patch.insert(
                serde_yaml::Value::String("insert".into()),
                serde_yaml::Value::Sequence(vec![serde_yaml::Value::Mapping(entry)]),
            );
            entries.push(serde_yaml::Value::Mapping(patch));
        }
    }
    Ok(())
}

// The normalized MCP entry omits patch-level options such as disabled and id.
// Never destroy an original we cannot reconstruct, even if its command matches.
fn dsh_reproducible(entries: &[serde_yaml::Value], key: &str, raw: &Value) -> Result<bool> {
    let Some((i, _)) = dsh_find_key(entries, key) else {
        return Ok(false);
    };
    let mut generated = Vec::new();
    dsh_upsert(&mut generated, key, raw)?;
    if entries[i] == generated[0] {
        return Ok(true);
    }
    // v0.1.0 used the old product name in its self-registration plugin id.
    if key == "icedog" {
        generated[0]["insert"][0]["id"] = serde_yaml::Value::String("icedog-mcp-icedog".into());
        return Ok(entries[i] == generated[0]);
    }
    Ok(false)
}

/// DeepSeek Harness 的 MCP 以插件条目形式写在 `cordis.patch.yml` 中；
/// 写入时只按 `serverName` 增删改 icydog 托管条目，并同步已有 profile 文件。
fn dsh_write_entries(
    target: &NativeMcp,
    old: Option<&Map<String, Value>>,
    new: &Map<String, Value>,
) -> Result<()> {
    if dsh_root(&target.path).is_none() {
        return Err(msg(format!(
            "invalid DeepSeek Harness config path: {}",
            target.path.display()
        )));
    }
    let old_map = old.cloned().unwrap_or_default();
    let removed: Vec<&String> = old_map
        .keys()
        .filter(|key| !new.contains_key(*key))
        .collect();
    let changed: Vec<(&String, &Value)> = new
        .iter()
        .filter(|(key, value)| old_map.get(*key) != Some(*value))
        .collect();
    if removed.is_empty() && changed.is_empty() {
        return Ok(());
    }
    for (key, value) in &changed {
        validate_dsh_key(key)?;
        if transport_type(value) == "sse" {
            return Err(msg("DeepSeek Harness does not support SSE MCP servers"));
        }
    }
    // Preflight all profiles before replacing even the first one. The old
    // map is a single profile's view, never proof about another profile.
    let mut writes = Vec::new();
    for profile in cleanup_targets(target) {
        let path = profile.path;
        let mut entries = dsh_read_path(&path)?.unwrap_or_default();
        let current = dsh_servers(&entries)?;
        let mut modified = false;
        for &key in &removed {
            if current.get(key) == old_map.get(key)
                && dsh_reproducible(&entries, key, &old_map[key])?
                && let Some((i, j)) = dsh_find_key(&entries, key)
            {
                dsh_remove_at(&mut entries, i, j);
                modified = true;
            } else if changed.iter().any(|(name, _)| **name == crate::adapters::mcp_key_for(key)) {
                return Err(msg(format!(
                    "DeepSeek Harness original changed in {}",
                    path.display()
                )));
            }
        }
        for &(key, value) in &changed {
            if current.get(key) == Some(value) {
                continue;
            }
            if dsh_find_key(&entries, key).is_some()
                && (!old_map.contains_key(key)
                    || current.get(key) != old_map.get(key)
                    || !dsh_reproducible(&entries, key, &old_map[key])?)
            {
                return Err(msg(format!(
                    "conflicting DeepSeek Harness server {key} in {}",
                    path.display()
                )));
            }
            dsh_upsert(&mut entries, key, value)?;
            modified = true;
        }
        if modified {
            // As elsewhere in this adapter, serialization drops YAML comments.
            let text = serde_yaml::to_string(&serde_yaml::Value::Sequence(entries))
                .map_err(|e| msg(format!("failed to write DeepSeek Harness profile: {e}")))?;
            writes.push((path, text));
        }
    }
    for (path, text) in writes {
        write_file(&path, text.as_bytes())?;
    }
    Ok(())
}

// ============================================================================
// Entry projection
// ============================================================================

fn transport_type(value: &Value) -> String {
    let explicit = value.get("type").and_then(Value::as_str).map(|t| match t {
        "streamable-http" | "streamableHttp" => "http",
        "local" => "stdio",
        other => other,
    });
    let has_command = value
        .get("command")
        .and_then(Value::as_str)
        .is_some_and(|s| !s.trim().is_empty());
    let has_url = value
        .get("url")
        .and_then(Value::as_str)
        .is_some_and(|s| !s.trim().is_empty());
    match explicit {
        None | Some("stdio") if !has_command && has_url => "http".into(),
        Some(t) => t.into(),
        None => "stdio".into(),
    }
}

fn non_empty_object(value: Option<&Value>) -> Option<Value> {
    value
        .filter(|v| v.as_object().is_some_and(|m| !m.is_empty()))
        .cloned()
}

fn non_empty_array(value: Option<&Value>) -> Option<Value> {
    value
        .filter(|v| v.as_array().is_some_and(|a| !a.is_empty()))
        .cloned()
}

fn validate_pi_key(key: &str) -> Result<()> {
    if key.is_empty()
        || !key
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    {
        return Err(msg(format!(
            "Pi MCP server names may only contain letters, digits, '_' and '-': {key}"
        )));
    }
    Ok(())
}

fn validate_dsh_key(key: &str) -> Result<()> {
    if key.is_empty()
        || key.chars().count() > 32
        || !key
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    {
        return Err(msg(format!(
            "DeepSeek Harness MCP names must be 1-32 letters, digits, '-' or '_': {key}"
        )));
    }
    Ok(())
}

/// Project a canonical manifest into the client's native entry shape.
pub fn render_entry(style: EntryStyle, key: &str, manifest: &Value) -> Result<Value> {
    let Some(obj) = manifest.as_object() else {
        return Err(msg("MCP server definition must be a JSON object"));
    };
    let typ = transport_type(manifest);
    let typed = |enabled: bool, disabled: Option<bool>| -> Value {
        let mut out = obj.clone();
        out.remove("transport");
        out.insert("type".into(), Value::String(typ.clone()));
        if enabled {
            out.insert("enabled".into(), Value::Bool(true));
        }
        if let Some(disabled) = disabled {
            out.insert("disabled".into(), Value::Bool(disabled));
        }
        Value::Object(out)
    };
    match style {
        EntryStyle::Raw => Ok(manifest.clone()),
        EntryStyle::TypedEnabled => Ok(typed(true, None)),
        EntryStyle::Gemini => {
            let mut out = obj.clone();
            out.remove("transport");
            out.remove("type");
            if typ == "http"
                && let Some(url) = out.remove("url")
            {
                out.insert("httpUrl".into(), url);
            }
            Ok(Value::Object(out))
        }
        EntryStyle::Pi => {
            validate_pi_key(key)?;
            if typ == "sse" {
                return Err(msg("Pi does not support SSE MCP servers"));
            }
            Ok(typed(true, None))
        }
        EntryStyle::Antigravity => {
            if typ == "sse" {
                return Err(msg("Antigravity does not support SSE MCP servers"));
            }
            Ok(typed(false, Some(false)))
        }
        EntryStyle::Dsh => {
            validate_dsh_key(key)?;
            if typ == "sse" {
                return Err(msg("DeepSeek Harness does not support SSE MCP servers"));
            }
            Ok(typed(false, None))
        }
        EntryStyle::OpenCode => {
            let mut out = Map::new();
            if typ == "stdio" {
                out.insert("type".into(), json!("local"));
                let command = obj
                    .get("command")
                    .cloned()
                    .unwrap_or_else(|| Value::String(String::new()));
                let mut arr = vec![command];
                if let Some(args) = obj.get("args").and_then(Value::as_array) {
                    arr.extend(args.iter().cloned());
                }
                out.insert("command".into(), Value::Array(arr));
                if let Some(env) = non_empty_object(obj.get("env")) {
                    out.insert("environment".into(), env);
                }
            } else {
                out.insert("type".into(), json!("remote"));
                if let Some(url) = obj.get("url") {
                    out.insert("url".into(), url.clone());
                }
                if let Some(headers) = non_empty_object(obj.get("headers")) {
                    out.insert("headers".into(), headers);
                }
            }
            out.insert("enabled".into(), json!(true));
            Ok(Value::Object(out))
        }
        EntryStyle::Hermes => {
            let mut out = Map::new();
            if typ == "stdio" {
                if let Some(command) = obj.get("command") {
                    out.insert("command".into(), command.clone());
                }
                if let Some(args) = non_empty_array(obj.get("args")) {
                    out.insert("args".into(), args);
                }
                if let Some(env) = non_empty_object(obj.get("env")) {
                    out.insert("env".into(), env);
                }
            } else {
                if let Some(url) = obj.get("url") {
                    out.insert("url".into(), url.clone());
                }
                if let Some(headers) = non_empty_object(obj.get("headers")) {
                    out.insert("headers".into(), headers);
                }
            }
            out.insert("enabled".into(), json!(true));
            Ok(Value::Object(out))
        }
        EntryStyle::Codex | EntryStyle::Grok => {
            let mut out = obj.clone();
            out.remove("transport");
            out.remove("type");
            if typ == "stdio" {
                for field in [
                    "url",
                    "headers",
                    "http_headers",
                    "bearer_token_env_var",
                    "oauth_resource",
                ] {
                    out.remove(field);
                }
            } else {
                for field in ["command", "args", "env", "cwd"] {
                    out.remove(field);
                }
                if style == EntryStyle::Codex
                    && let Some(headers) = out.remove("headers")
                {
                    out.insert("http_headers".into(), headers);
                }
            }
            Ok(Value::Object(out))
        }
    }
}

/// Normalize a native entry back to a canonical manifest. Adopted manifests
/// may carry a `type` field that icydog's own `mcp.toml` files omit.
pub fn parse_entry(style: EntryStyle, native: &Value) -> Value {
    match style {
        EntryStyle::Raw => native.clone(),
        EntryStyle::TypedEnabled
        | EntryStyle::Pi
        | EntryStyle::Antigravity
        | EntryStyle::Dsh => normalize_typed(native),
        EntryStyle::Gemini => {
            let mut out = native.clone();
            if let Some(obj) = out.as_object_mut() {
                obj.remove("transport");
                if let Some(http_url) = obj.remove("httpUrl") {
                    obj.insert("url".into(), http_url);
                    obj.insert("type".into(), json!("http"));
                }
                if obj.get("type").and_then(Value::as_str).is_none() {
                    let typ = if obj.contains_key("command") {
                        "stdio"
                    } else if obj.contains_key("url") {
                        "sse"
                    } else {
                        "stdio"
                    };
                    obj.insert("type".into(), json!(typ));
                } else {
                    let typ = transport_type(&Value::Object(obj.clone()));
                    obj.insert("type".into(), Value::String(typ));
                }
            }
            out
        }
        EntryStyle::OpenCode => {
            let Some(obj) = native.as_object() else {
                return native.clone();
            };
            let mut out = Map::new();
            match obj.get("type").and_then(Value::as_str).unwrap_or("local") {
                "local" => {
                    out.insert("type".into(), json!("stdio"));
                    if let Some(arr) = obj.get("command").and_then(Value::as_array) {
                        if let Some(cmd) = arr.first().and_then(Value::as_str) {
                            out.insert("command".into(), json!(cmd));
                        }
                        if arr.len() > 1 {
                            out.insert("args".into(), Value::Array(arr[1..].to_vec()));
                        }
                    }
                    if let Some(env) = non_empty_object(obj.get("environment")) {
                        out.insert("env".into(), env);
                    }
                }
                "remote" => {
                    out.insert("type".into(), json!("http"));
                    if let Some(url) = obj.get("url") {
                        out.insert("url".into(), url.clone());
                    }
                    if let Some(headers) = non_empty_object(obj.get("headers")) {
                        out.insert("headers".into(), headers);
                    }
                }
                _ => return normalize_typed(native),
            }
            Value::Object(out)
        }
        EntryStyle::Hermes => {
            let Some(obj) = native.as_object() else {
                return native.clone();
            };
            let mut out = Map::new();
            if obj.contains_key("command") {
                out.insert("type".into(), json!("stdio"));
                for field in ["command", "args", "env"] {
                    if let Some(value) = obj.get(field) {
                        out.insert(field.into(), value.clone());
                    }
                }
            } else if obj.contains_key("url") {
                let typ = if obj.get("transport").and_then(Value::as_str) == Some("sse") {
                    "sse"
                } else {
                    "http"
                };
                out.insert("type".into(), json!(typ));
                for field in ["url", "headers"] {
                    if let Some(value) = obj.get(field) {
                        out.insert(field.into(), value.clone());
                    }
                }
            } else {
                return native.clone();
            }
            Value::Object(out)
        }
        EntryStyle::Codex => {
            let mut out = native.clone();
            if let Some(obj) = out.as_object_mut() {
                obj.remove("type");
                obj.remove("transport");
                if let Some(headers) = obj.remove("http_headers") {
                    obj.insert("headers".into(), headers);
                }
                let typ = if obj.contains_key("url") {
                    "http"
                } else {
                    "stdio"
                };
                obj.insert("type".into(), json!(typ));
            }
            out
        }
        EntryStyle::Grok => {
            let mut out = native.clone();
            if let Some(obj) = out.as_object_mut() {
                obj.remove("transport");
                obj.remove("type");
                let typ = if obj.contains_key("url") {
                    "http"
                } else {
                    "stdio"
                };
                obj.insert("type".into(), json!(typ));
            }
            out
        }
    }
}

fn normalize_typed(native: &Value) -> Value {
    let mut out = native.clone();
    let Some(obj) = out.as_object_mut() else {
        return out;
    };
    obj.remove("enabled");
    obj.remove("disabled");
    if let Some(transport) = obj.remove("transport") {
        obj.insert("type".into(), transport);
    }
    let typ = transport_type(&Value::Object(obj.clone()));
    obj.insert("type".into(), Value::String(typ));
    out
}

/// Whether an existing native entry describes the same server as a canonical
/// manifest, tolerating a missing or inferred `type` field.
pub fn manifest_matches(manifest: &Value, other: &Value) -> bool {
    if manifest == other {
        return true;
    }
    let (Some(a), Some(b)) = (manifest.as_object(), other.as_object()) else {
        return false;
    };
    let strip = |map: &Map<String, Value>| -> Map<String, Value> {
        map.iter()
            .filter(|(key, _)| key.as_str() != "type" && key.as_str() != "transport")
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect()
    };
    strip(a) == strip(b)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stdio_manifest() -> Value {
        json!({"command": "npx", "args": ["-y", "pkg"], "env": {"A": "1"}})
    }

    fn http_manifest() -> Value {
        json!({"url": "https://example.com/mcp", "headers": {"X": "1"}})
    }

    #[test]
    fn entry_styles_render_and_parse() {
        let stdio = stdio_manifest();
        let http = http_manifest();

        assert_eq!(render_entry(EntryStyle::Raw, "k", &stdio).unwrap(), stdio);

        let enabled = render_entry(EntryStyle::TypedEnabled, "k", &stdio).unwrap();
        assert_eq!(enabled["enabled"], true);
        assert!(parse_entry(EntryStyle::TypedEnabled, &enabled).get("enabled").is_none());

        let gemini = render_entry(EntryStyle::Gemini, "k", &http).unwrap();
        assert_eq!(gemini["httpUrl"], "https://example.com/mcp");
        assert!(gemini.get("url").is_none() && gemini.get("type").is_none());
        let parsed = parse_entry(EntryStyle::Gemini, &gemini);
        assert_eq!(parsed["type"], "http");
        assert_eq!(parsed["url"], "https://example.com/mcp");

        let opencode = render_entry(EntryStyle::OpenCode, "k", &stdio).unwrap();
        assert_eq!(opencode["type"], "local");
        assert_eq!(opencode["command"], json!(["npx", "-y", "pkg"]));
        assert_eq!(opencode["environment"]["A"], "1");
        assert_eq!(opencode["enabled"], true);
        let parsed = parse_entry(EntryStyle::OpenCode, &opencode);
        assert_eq!(parsed["type"], "stdio");
        assert_eq!(parsed["command"], "npx");
        assert_eq!(parsed["args"], json!(["-y", "pkg"]));
        assert_eq!(parsed["env"]["A"], "1");
        let remote = render_entry(EntryStyle::OpenCode, "k", &http).unwrap();
        assert_eq!(remote["type"], "remote");
        assert_eq!(parse_entry(EntryStyle::OpenCode, &remote)["type"], "http");

        let hermes = render_entry(EntryStyle::Hermes, "k", &http).unwrap();
        assert_eq!(hermes, json!({"url": "https://example.com/mcp", "headers": {"X": "1"}, "enabled": true}));
        assert_eq!(parse_entry(EntryStyle::Hermes, &hermes)["type"], "http");

        let codex = render_entry(EntryStyle::Codex, "k", &http).unwrap();
        assert_eq!(codex, json!({"url": "https://example.com/mcp", "http_headers": {"X": "1"}}));
        let parsed = parse_entry(EntryStyle::Codex, &codex);
        assert_eq!(parsed["headers"]["X"], "1");
        assert_eq!(parsed["type"], "http");
        let codex_stdio = render_entry(EntryStyle::Codex, "k", &stdio).unwrap();
        assert_eq!(codex_stdio, stdio);

        let grok = render_entry(EntryStyle::Grok, "k", &http).unwrap();
        assert_eq!(grok, http);

        let pi = render_entry(EntryStyle::Pi, "icydog-a", &http).unwrap();
        assert_eq!(pi["enabled"], true);
        assert_eq!(pi["type"], "http");
        let sse = json!({"type": "sse", "url": "https://example.com/sse"});
        assert!(render_entry(EntryStyle::Pi, "icydog-a", &sse).is_err());
        assert!(render_entry(EntryStyle::Pi, "bad.key", &http).is_err());
        assert!(render_entry(EntryStyle::Antigravity, "k", &sse).is_err());
        assert!(render_entry(EntryStyle::Dsh, "k", &sse).is_err());
        assert!(render_entry(EntryStyle::Dsh, "bad.key", &http).is_err());
        let agy = render_entry(EntryStyle::Antigravity, "k", &http).unwrap();
        assert_eq!(agy["disabled"], false);
        assert_eq!(agy["type"], "http");

        let dsh = render_entry(EntryStyle::Dsh, "k", &http).unwrap();
        assert_eq!(dsh["type"], "http");
        assert_eq!(parse_entry(EntryStyle::Dsh, &dsh), dsh);
    }

    #[test]
    fn toml_servers_keep_other_config() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("config.toml");
        fs::write(&path, "model = \"gpt\" # keep\n\n[mcp_servers.mine]\ncommand = \"old\"\n").unwrap();
        let target = NativeMcp {
            path: path.clone(),
            kind: FileKind::TomlMcpServers,
            style: EntryStyle::Codex,
        };
        let old = read_entries(&target).unwrap().unwrap();
        assert_eq!(old["mine"]["command"], "old");
        let mut new = old.clone();
        new.insert(
            "icydog-demo".into(),
            render_entry(EntryStyle::Codex, "icydog-demo", &http_manifest()).unwrap(),
        );
        new.insert(
            "icydog-stdio".into(),
            render_entry(EntryStyle::Codex, "icydog-stdio", &stdio_manifest()).unwrap(),
        );
        write_entries(&target, Some(&old), &new).unwrap();
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("# keep"), "{text}");
        let read = read_entries(&target).unwrap().unwrap();
        assert_eq!(read, new);

        let mut removed = read.clone();
        removed.remove("mine");
        write_entries(&target, Some(&read), &removed).unwrap();
        assert!(!read_entries(&target).unwrap().unwrap().contains_key("mine"));
    }

    #[test]
    fn hermes_yaml_replaces_only_mcp_section() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("config.yaml");
        fs::write(
            &path,
            "model: x # keep\nmcp_servers:\n  old:\n    command: a\nother:\n  nested: true\n",
        )
        .unwrap();
        let target = NativeMcp {
            path: path.clone(),
            kind: FileKind::HermesYaml,
            style: EntryStyle::Hermes,
        };
        let old = read_entries(&target).unwrap().unwrap();
        assert!(old.contains_key("old"));
        let mut new = Map::new();
        new.insert(
            "icydog-demo".into(),
            render_entry(EntryStyle::Hermes, "icydog-demo", &stdio_manifest()).unwrap(),
        );
        write_entries(&target, Some(&old), &new).unwrap();
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("# keep"), "{text}");
        assert!(text.contains("other:"), "{text}");
        assert_eq!(read_entries(&target).unwrap().unwrap(), new);
    }

    #[test]
    fn opencode_flat_and_v2_layouts() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("opencode.jsonc");
        fs::write(
            &path,
            "{\n  // comment\n  \"mcp\": {\n    \"mine\": { \"type\": \"local\", \"command\": [\"a\"], \"enabled\": true },\n  },\n}\n",
        )
        .unwrap();
        let target = NativeMcp {
            path: path.clone(),
            kind: FileKind::OpenCodeJson,
            style: EntryStyle::OpenCode,
        };
        let old = read_entries(&target).unwrap().unwrap();
        let mut new = old.clone();
        new.insert(
            "icydog-demo".into(),
            render_entry(EntryStyle::OpenCode, "icydog-demo", &stdio_manifest()).unwrap(),
        );
        write_entries(&target, Some(&old), &new).unwrap();
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("// comment"), "{text}");
        assert_eq!(read_entries(&target).unwrap().unwrap(), new);

        // v2 layout: writes under mcp.servers without `enabled`.
        let v2_path = tmp.path().join("v2.json");
        fs::write(
            &v2_path,
            "{\"mcp\": {\"servers\": {\"native\": {\"type\": \"remote\", \"url\": \"https://native\"}}}}",
        )
        .unwrap();
        let v2 = NativeMcp {
            path: v2_path.clone(),
            kind: FileKind::OpenCodeJson,
            style: EntryStyle::OpenCode,
        };
        let old = read_entries(&v2).unwrap().unwrap();
        assert_eq!(old["native"]["enabled"], true);
        let mut new = old.clone();
        new.insert(
            "icydog-demo".into(),
            render_entry(EntryStyle::OpenCode, "icydog-demo", &http_manifest()).unwrap(),
        );
        write_entries(&v2, Some(&old), &new).unwrap();
        let doc: Value = serde_json::from_str(&fs::read_to_string(&v2_path).unwrap()).unwrap();
        let stored = &doc["mcp"]["servers"]["icydog-demo"];
        assert_eq!(stored["type"], "remote");
        assert!(stored.get("enabled").is_none());
        assert!(doc["mcp"].get("icydog-demo").is_none());
        assert_eq!(read_entries(&v2).unwrap().unwrap(), new);
    }

    #[test]
    fn dsh_cleanup_reads_and_writes_only_the_selected_profile() {
        let tmp = tempfile::tempdir().unwrap();
        let target = NativeMcp {
            path: tmp.path().join("profiles/web/cordis.patch.yml"),
            kind: FileKind::DshProfiles,
            style: EntryStyle::Dsh,
        };
        for name in ["headless", "acp"] {
            let path = tmp.path().join("profiles").join(name).join("cordis.patch.yml");
            write_file(&path, b"[]").unwrap();
        }
        let profiles = cleanup_targets(&target);
        assert_eq!(profiles.len(), 4);
        let mut managed = Map::new();
        managed.insert("icydog".into(), json!({"type":"stdio","command":"app","args":["mcp"]}));
        let mut user = managed.clone();
        user.get_mut("icydog").unwrap()["env"] = json!({"KEEP":"yes"});
        write_entries(&target, None, &managed).unwrap();
        write_entries(&profiles[1], Some(&managed), &user).unwrap();
        let untouched = fs::read(&profiles[1].path).unwrap();
        for profile in &profiles {
            let old = read_entries(profile).unwrap().unwrap();
            if old == managed {
                write_entries(profile, Some(&old), &Map::new()).unwrap();
            }
        }
        assert_eq!(fs::read(&profiles[1].path).unwrap(), untouched);
        for (i, profile) in profiles.iter().enumerate() {
            let old = read_entries(profile).unwrap().unwrap();
            if i == 1 {
                assert_eq!(old, user);
            } else {
                assert!(old.is_empty());
            }
        }
    }

    #[test]
    fn dsh_aggregate_writes_preflight_secondary_conflicts_and_preserve_edits() {
        let tmp = tempfile::tempdir().unwrap();
        let target = NativeMcp {
            path: tmp.path().join("profiles/web/cordis.patch.yml"),
            kind: FileKind::DshProfiles,
            style: EntryStyle::Dsh,
        };
        let profiles = cleanup_targets(&target);
        let mut user = Map::new();
        user.insert("icydog-demo".into(), json!({"type":"stdio","command":"custom"}));
        let mut managed = Map::new();
        managed.insert("icydog-demo".into(), json!({"type":"stdio","command":"app"}));
        write_entries(&profiles[1], None, &user).unwrap();
        write_file(&profiles[0].path, b"[]").unwrap();
        let untouched = fs::read(&profiles[1].path).unwrap();
        assert!(write_entries(&target, None, &managed).is_err());
        assert_eq!(fs::read(&profiles[0].path).unwrap(), b"[]");
        write_entries(&profiles[0], None, &managed).unwrap();
        let mut updated = managed.clone();
        updated.get_mut("icydog-demo").unwrap()["command"] = json!("new");
        assert!(write_entries(&target, Some(&managed), &updated).is_err());
        assert_eq!(read_entries(&target).unwrap().unwrap(), managed);
        write_entries(&target, Some(&managed), &Map::new()).unwrap();
        assert!(read_entries(&target).unwrap().unwrap().is_empty());
        assert_eq!(fs::read(&profiles[1].path).unwrap(), untouched);
    }

    #[test]
    fn dsh_adoption_requires_matching_originals_and_free_destination_in_every_profile() {
        let tmp = tempfile::tempdir().unwrap();
        let target = NativeMcp {
            path: tmp.path().join("profiles/web/cordis.patch.yml"),
            kind: FileKind::DshProfiles,
            style: EntryStyle::Dsh,
        };
        let profiles = cleanup_targets(&target);
        let raw = json!({"type":"stdio","command":"demo"});
        let mut original = Map::new();
        original.insert("demo".into(), raw.clone());
        write_entries(&profiles[0], None, &original).unwrap();
        assert!(!can_adopt_entry(&target, "demo", &raw).unwrap());
        write_entries(&profiles[1], None, &original).unwrap();
        assert!(can_adopt_entry(&target, "demo", &raw).unwrap());
        let mut occupied = original.clone();
        occupied.insert("icydog-demo".into(), raw.clone());
        write_entries(&profiles[1], Some(&original), &occupied).unwrap();
        assert!(!can_adopt_entry(&target, "demo", &raw).unwrap());
        let mut different = original.clone();
        different.get_mut("demo").unwrap()["command"] = json!("other");
        write_entries(&profiles[1], Some(&occupied), &different).unwrap();
        assert!(!can_adopt_entry(&target, "demo", &raw).unwrap());
        let mut plugin = Vec::new();
        dsh_upsert(&mut plugin, "demo", &raw).unwrap();
        plugin[0]["insert"][0]["disabled"] = serde_yaml::Value::Bool(true);
        let text = serde_yaml::to_string(&plugin).unwrap();
        write_file(&profiles[1].path, text.as_bytes()).unwrap();
        assert!(!can_adopt_entry(&target, "demo", &raw).unwrap());
        write_entries(&profiles[1], Some(&original), &Map::new()).unwrap();
        assert_eq!(fs::read_to_string(&profiles[1].path).unwrap(), text);
    }

    #[test]
    fn dsh_profiles_roundtrip_and_preserve_other_patches() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join(".dsh");
        let web = root.join("profiles/web/cordis.patch.yml");
        fs::create_dir_all(web.parent().unwrap()).unwrap();
        fs::write(
            &web,
            "# keep\n- id: other\n  name: some-plugin\n  config:\n    x: 1\n",
        )
        .unwrap();
        let target = NativeMcp {
            path: web.clone(),
            kind: FileKind::DshProfiles,
            style: EntryStyle::Dsh,
        };
        let old = read_entries(&target).unwrap().unwrap();
        assert!(old.is_empty());
        let mut new = Map::new();
        new.insert(
            "icydog-demo".into(),
            render_entry(EntryStyle::Dsh, "icydog-demo", &stdio_manifest()).unwrap(),
        );
        write_entries(&target, Some(&old), &new).unwrap();
        assert!(root.join("profiles/desktop/cordis.patch.yml").exists());
        let read = read_entries(&target).unwrap().unwrap();
        assert_eq!(read, new);
        let text = fs::read_to_string(&web).unwrap();
        assert!(text.contains("some-plugin"), "{text}");

        let mut more = read.clone();
        more.insert(
            "icydog-web".into(),
            render_entry(EntryStyle::Dsh, "icydog-web", &http_manifest()).unwrap(),
        );
        write_entries(&target, Some(&read), &more).unwrap();
        let read = read_entries(&target).unwrap().unwrap();
        assert_eq!(read, more);
        assert_eq!(read["icydog-web"]["type"], "http");

        let mut less = read.clone();
        less.remove("icydog-demo");
        write_entries(&target, Some(&read), &less).unwrap();
        let read = read_entries(&target).unwrap().unwrap();
        assert_eq!(read, less);
        let desktop: serde_yaml::Value =
            serde_yaml::from_str(&fs::read_to_string(root.join("profiles/desktop/cordis.patch.yml")).unwrap()).unwrap();
        assert!(desktop.is_sequence());
    }
}
