//! Only explicit user-level Codex plugin switches are editable. The download
//! cache can outlive an installation and also contains account-managed plugins.
use super::{AgentPlugin, latest_version_dir, manifest_str, msg, plugin, read_manifest};
use crate::adapters::{self, AdapterEnv};
use crate::error::Result;
use crate::state;
use std::fs;
use std::ops::Range;
use std::path::Path;

struct Switch<'a> {
    id: &'a str,
    name: &'a str,
    market: &'a str,
    enabled: bool,
    span: Range<usize>,
}

fn valid_part(part: &str) -> bool {
    !part.is_empty()
        && !part.ends_with('.')
        && part
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

fn read_config(path: &Path) -> Result<String> {
    match fs::symlink_metadata(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(String::new()),
        Err(e) => return Err(e.into()),
        Ok(meta) if !meta.is_file() => return Err(msg("Codex config.toml must be a regular file")),
        _ => {}
    }
    Ok(fs::read_to_string(path)?)
}

fn parse(text: &str) -> Result<toml_edit::Document<&str>> {
    // TOML diagnostics include source lines, which may contain credentials.
    toml_edit::Document::parse(text.strip_prefix('\u{feff}').unwrap_or(text))
        .map_err(|_| msg("invalid TOML in Codex config.toml"))
}

fn switches<'a>(doc: &'a toml_edit::Document<&str>) -> Result<Vec<Switch<'a>>> {
    let Some(plugins) = doc.get("plugins") else {
        return Ok(Vec::new());
    };
    let table = plugins
        .as_table_like()
        .ok_or_else(|| msg("invalid Codex plugins table"))?;
    let mut entries = Vec::new();
    for (id, entry) in table.iter() {
        let Some((name, market)) = id.split_once('@') else {
            continue;
        };
        if !valid_part(name) || !valid_part(market) {
            continue;
        }
        let settings = entry
            .as_table_like()
            .ok_or_else(|| msg("invalid Codex plugins table"))?;
        let Some(value) = settings.get("enabled") else {
            // A plugin may only have nested MCP settings or inherit its policy.
            continue;
        };
        let enabled = value
            .as_bool()
            .ok_or_else(|| msg("invalid Codex plugin enabled value"))?;
        let span = value
            .span()
            .ok_or_else(|| msg("invalid Codex plugins table"))?;
        entries.push(Switch {
            id,
            name,
            market,
            enabled,
            span,
        });
    }
    Ok(entries)
}

pub(super) fn list(env: &AdapterEnv) -> Result<Vec<AgentPlugin>> {
    let root = adapters::client_root(env, adapters::CLIENT_CODEX)?;
    let text = read_config(&root.join("config.toml"))?;
    let doc = parse(&text)?;
    let cache = root.join("plugins/cache");
    let mut out = Vec::new();
    for entry in switches(&doc)? {
        let dir = cache.join(entry.market).join(entry.name);
        let manifest = latest_version_dir(&dir)
            .and_then(|version| read_manifest(&version.join(".codex-plugin/plugin.json")))
            .filter(|m| m["name"].as_str() == Some(entry.name));
        let manifest = manifest.as_ref();
        let name = manifest_str(manifest.and_then(|m| m.get("interface")), "displayName")
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| entry.name.to_owned());
        out.push(plugin(
            entry.id,
            name,
            manifest_str(manifest, "version"),
            manifest_str(manifest, "description"),
            entry.enabled,
        ));
    }
    Ok(out)
}

pub(super) fn set_enabled(env: &AdapterEnv, id: &str, enabled: bool) -> Result<()> {
    let path = adapters::client_root(env, adapters::CLIENT_CODEX)?.join("config.toml");
    let text = read_config(&path)?;
    let doc = parse(&text)?;
    let entry = switches(&doc)?
        .into_iter()
        .find(|s| s.id == id)
        .ok_or_else(|| msg(format!("plugin not found: {id}")))?;
    if entry.enabled == enabled {
        return Ok(());
    }

    // Splice the original boolean token only. Re-serializing the document can
    // change comments, inline tables, newlines or the UTF-8 BOM.
    let offset = text.len() - doc.raw().len();
    let range = entry.span.start + offset..entry.span.end + offset;
    if text.get(range.clone()) != Some(if entry.enabled { "true" } else { "false" }) {
        return Err(msg("invalid Codex plugin enabled value"));
    }
    let mut updated = text.clone();
    updated.replace_range(range, if enabled { "true" } else { "false" });
    if read_config(&path)? != text {
        return Err(msg("Codex config.toml changed during plugin update"));
    }
    state::atomic_write(&path, updated.as_bytes())
}
