//! Local switches and account installations have separate sources of truth.
//! A cached manifest only provides presentation data for a known plugin.
mod inventory;

use super::{
    AccountIssue, AgentPlugin, AgentPlugins, latest_version_dir, manifest_str, msg, plugin,
    read_manifest,
};
use crate::adapters::{self, AdapterEnv};
use crate::error::Result;
use crate::state;
use serde_json::Value;
use std::collections::BTreeMap;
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

const REMOTE: &str = "openai-curated-remote";

fn editable_market(market: &str) -> bool {
    !["openai-bundled", "openai-primary-runtime", REMOTE]
        .iter()
        .any(|reserved| market.eq_ignore_ascii_case(reserved))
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

fn describe(
    root: &Path,
    name: &str,
    market: &str,
    version: Option<&str>,
    enabled: bool,
) -> AgentPlugin {
    let dir = root.join("plugins/cache").join(market).join(name);
    let installed = version.filter(|s| valid_part(s));
    let version_dir = match installed {
        Some(v) => Some(dir.join(v)),
        None => latest_version_dir(&dir),
    };
    let manifest = version_dir.and_then(|base| {
        [".codex-plugin/plugin.json", "plugin.json"]
            .iter()
            .filter_map(|file| read_manifest(&base.join(file)))
            .find(|m| m["name"].as_str() == Some(name))
    });
    let manifest = manifest.as_ref();
    let interface = manifest.and_then(|m| {
        m.get("interface")
            .or_else(|| m.pointer("/extensions/com.openai/interface"))
    });
    let display = manifest_str(interface, "displayName")
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| name.to_owned());
    let description = manifest_str(interface, "shortDescription")
        .filter(|s| !s.trim().is_empty())
        .or_else(|| manifest_str(manifest, "description"));
    let mut item = plugin(
        format!("{name}@{market}"),
        display,
        installed
            .map(str::to_owned)
            .or_else(|| manifest_str(manifest, "version")),
        description,
        enabled,
    );
    item.read_only = !editable_market(market);
    item
}

pub(super) fn list(env: &AdapterEnv) -> Result<Vec<AgentPlugin>> {
    let root = adapters::client_root(env, adapters::CLIENT_CODEX)?;
    let text = read_config(&root.join("config.toml"))?;
    let doc = parse(&text)?;
    Ok(switches(&doc)?
        .into_iter()
        .filter(|s| editable_market(s.market))
        .map(|s| describe(&root, s.name, s.market, None, s.enabled))
        .collect())
}

pub(super) fn include_account(env: &AdapterEnv, out: &mut AgentPlugins) -> Result<()> {
    let root = adapters::client_root(env, adapters::CLIENT_CODEX)?;
    // Sandboxed tests and development never consult a real Codex account.
    let installed = if env.sandbox.is_none() {
        inventory::installed(&root)
    } else {
        Err(AccountIssue::Isolated)
    };
    match installed {
        Ok(value) => merge_account(&root, out, Some(&value)),
        Err(issue) => {
            out.partial = true;
            out.account_issue = Some(issue);
        }
    }
    Ok(())
}

fn merge_account(root: &Path, out: &mut AgentPlugins, inventory: Option<&Value>) {
    let installed = inventory
        .and_then(|v| v.get("installed"))
        .and_then(Value::as_array);
    out.partial = installed.is_none();
    let mut seen = std::collections::BTreeSet::new();
    for row in installed.into_iter().flatten() {
        if !row["installed"].is_boolean() || !row["marketplaceName"].is_string() {
            out.partial = true;
            continue;
        }
        if row["installed"] != true || row["marketplaceName"] != REMOTE {
            continue;
        }
        if !row["installPolicy"].is_string() {
            out.partial = true;
            continue;
        }
        let (Some(id), Some(enabled)) = (row["pluginId"].as_str(), row["enabled"].as_bool()) else {
            out.partial = true;
            continue;
        };
        let Some((name, REMOTE)) = id.split_once('@') else {
            out.partial = true;
            continue;
        };
        // Codex Desktop exposes Sound on its Plugins tab even though the
        // service distributes it as a default app. Never infer an installation
        // from the package name or a cached directory alone.
        let visible_default = name == "audiogen"
            && row["installPolicy"] == "INSTALLED_BY_DEFAULT"
            && row["installPolicySource"] != "WORKSPACE_SETTING";
        let user_plugin = row["installPolicy"] == "AVAILABLE"
            && row["installPolicySource"] != "IMPLICIT_CANONICAL_APP";
        if !visible_default && !user_plugin {
            continue;
        }
        if !valid_part(name) || !seen.insert(id) {
            continue;
        }
        let mut item = describe(root, name, REMOTE, row["version"].as_str(), enabled);
        // Account installations can exist before materialization on this machine.
        if let Some(interface) = row.get("interface") {
            if let Some(display) =
                manifest_str(Some(interface), "displayName").filter(|text| !text.trim().is_empty())
            {
                item.name = display;
            }
            if let Some(description) = manifest_str(Some(interface), "shortDescription")
                .filter(|text| !text.trim().is_empty())
            {
                item.description = Some(description);
            }
        }
        out.plugins.push(item);
    }
    out.plugins
        .sort_by_cached_key(|p| (p.name.to_lowercase(), p.id.clone()));
    out.account_issue = out.partial.then_some(AccountIssue::InvalidResponse);
}

pub(super) fn set_enabled(env: &AdapterEnv, id: &str, enabled: bool) -> Result<()> {
    let path = adapters::client_root(env, adapters::CLIENT_CODEX)?.join("config.toml");
    let text = read_config(&path)?;
    let doc = parse(&text)?;
    let entry = switches(&doc)?
        .into_iter()
        .find(|s| s.id == id && editable_market(s.market))
        .ok_or_else(|| msg(format!("plugin not found: {id}")))?;
    apply_changes(&path, &text, &doc, [(entry, enabled)])
}

// Cleanup only restores already tracked switches. It cannot install, enable
// or recreate an absent entry and never needs an account lookup.
pub(crate) fn restore_switches(env: &AdapterEnv, saved: &BTreeMap<String, bool>) -> Result<()> {
    let path = adapters::client_root(env, adapters::CLIENT_CODEX)?.join("config.toml");
    let text = read_config(&path)?;
    let doc = parse(&text)?;
    let changes = switches(&doc)?
        .into_iter()
        .filter_map(|entry| saved.get(entry.id).map(|&enabled| (entry, enabled)));
    apply_changes(&path, &text, &doc, changes)
}

fn apply_changes<'a>(
    path: &Path,
    text: &str,
    doc: &toml_edit::Document<&str>,
    changes: impl IntoIterator<Item = (Switch<'a>, bool)>,
) -> Result<()> {
    // Splice the original boolean token only. Re-serializing the document can
    // change comments, inline tables, newlines or the UTF-8 BOM.
    let offset = text.len() - doc.raw().len();
    let mut changes: Vec<_> = changes
        .into_iter()
        .filter(|(entry, enabled)| entry.enabled != *enabled)
        .collect();
    if changes.is_empty() {
        return Ok(());
    }
    changes.sort_by_key(|(entry, _)| std::cmp::Reverse(entry.span.start));
    let mut updated = text.to_owned();
    for (entry, enabled) in changes {
        let range = entry.span.start + offset..entry.span.end + offset;
        if text.get(range.clone()) != Some(if entry.enabled { "true" } else { "false" }) {
            return Err(msg("invalid Codex plugin enabled value"));
        }
        updated.replace_range(range, if enabled { "true" } else { "false" });
    }
    if read_config(path)? != text {
        return Err(msg("Codex config.toml changed during plugin update"));
    }
    state::atomic_write(path, updated.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn row(name: &str) -> Value {
        json!({
            "pluginId": format!("{name}@{REMOTE}"),
            "marketplaceName": REMOTE,
            "version": "1.0.0",
            "name": name,
            "installPolicy": "AVAILABLE",
            "installed": true,
            "enabled": true
        })
    }

    fn empty() -> AgentPlugins {
        AgentPlugins {
            supported: true,
            partial: false,
            account_issue: None,
            plugins: vec![],
        }
    }

    #[test]
    fn account_inventory_excludes_defaults_and_uses_both_manifest_formats() {
        let temp = tempfile::tempdir().unwrap();
        let mut rows = Vec::new();
        for (key, display) in [
            ("ux-prototype", "UX Prototype"),
            ("audiogen", "Sound"),
            ("defense-factory", "Daybreak"),
            ("figma", "Figma"),
            ("github", "GitHub"),
            ("kling-ai-plugin", "Kling"),
            ("uiuxdesigner", "UI UX Designer"),
            ("cache-only", "Stale"),
        ] {
            let mut path = temp
                .path()
                .join("plugins/cache")
                .join(REMOTE)
                .join(key)
                .join("1.0.0");
            let mut manifest = json!({"name":key, "description":"long description"});
            let interface =
                json!({"displayName":display, "shortDescription":format!("About {display}")});
            if key == "ux-prototype" {
                manifest["extensions"] = json!({"com.openai":{"interface":interface}});
            } else {
                manifest["interface"] = interface;
                path.push(".codex-plugin");
            }
            fs::create_dir_all(&path).unwrap();
            fs::write(path.join("plugin.json"), manifest.to_string()).unwrap();
            if key != "cache-only" {
                rows.push(row(key));
            }
        }
        rows[0]["enabled"] = json!(false);
        rows.push(row("github"));
        for (key, field, value) in [
            ("pages", "installPolicy", json!("INSTALLED_BY_DEFAULT")),
            (
                "implicit",
                "installPolicySource",
                json!("IMPLICIT_CANONICAL_APP"),
            ),
            ("uninstalled", "installed", json!(false)),
            ("blocked", "installPolicy", json!("NOT_AVAILABLE")),
            ("other", "marketplaceName", json!("openai-bundled")),
        ] {
            let mut entry = row(key);
            entry[field] = value;
            rows.push(entry);
        }
        let mut result = empty();
        merge_account(temp.path(), &mut result, Some(&json!({"installed":rows})));
        assert!(!result.partial);
        let names: Vec<_> = result.plugins.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "Daybreak",
                "Figma",
                "GitHub",
                "Kling",
                "Sound",
                "UI UX Designer",
                "UX Prototype"
            ]
        );
        assert!(result.plugins.iter().all(|p| p.read_only));
        assert!(!result.plugins[6].enabled);
        assert_eq!(
            result.plugins[6].description.as_deref(),
            Some("About UX Prototype")
        );
    }

    #[test]
    fn desktop_sound_is_listed_only_when_codex_reports_it_installed() {
        let temp = tempfile::tempdir().unwrap();
        let mut audio = row("audiogen");
        audio["installPolicy"] = json!("INSTALLED_BY_DEFAULT");
        audio["installPolicySource"] = json!("IMPLICIT_CANONICAL_APP");
        audio["enabled"] = json!(false);
        audio["interface"] = json!({"displayName":"Sound","shortDescription":"Generate sound"});
        let mut other = audio.clone();
        other["pluginId"] = json!("system@openai-curated-remote");
        let mut out = empty();
        merge_account(
            temp.path(),
            &mut out,
            Some(&json!({"installed":[other,audio]})),
        );
        assert!(!out.partial);
        assert_eq!(out.plugins.len(), 1);
        assert_eq!(out.plugins[0].name, "Sound");
        assert_eq!(
            out.plugins[0].description.as_deref(),
            Some("Generate sound")
        );
        assert!(out.plugins[0].read_only && !out.plugins[0].enabled);
        for (field, value) in [
            ("installed", json!(false)),
            ("installPolicySource", json!("WORKSPACE_SETTING")),
        ] {
            let mut skipped = audio.clone();
            skipped[field] = value;
            let mut out = empty();
            merge_account(temp.path(), &mut out, Some(&json!({"installed":[skipped]})));
            assert!(out.plugins.is_empty());
        }
    }

    #[test]
    fn account_inventory_distinguishes_offline_empty_and_missing_manifest() {
        let temp = tempfile::tempdir().unwrap();
        for inventory in [None, Some(json!({})), Some(json!({"installed":null}))] {
            let mut result = empty();
            merge_account(temp.path(), &mut result, inventory.as_ref());
            assert!(result.partial && result.plugins.is_empty());
        }
        let mut result = empty();
        merge_account(temp.path(), &mut result, Some(&json!({"installed":[]})));
        assert!(!result.partial && result.plugins.is_empty());
        result
            .plugins
            .push(plugin("local@studio", "Local", None, None, false));
        merge_account(
            temp.path(),
            &mut result,
            Some(&json!({"installed":[row("brand-new"), row("../unsafe")]})),
        );
        assert_eq!(result.plugins.len(), 2);
        assert!(
            result
                .plugins
                .iter()
                .any(|p| p.name == "brand-new" && p.enabled && p.read_only)
        );
        assert!(
            result
                .plugins
                .iter()
                .any(|p| p.id == "local@studio" && !p.read_only)
        );
    }
}
