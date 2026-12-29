//! Restore what refresh originally took over, not everything subsequently
//! distributed by apply. The caller holds the state lock and saves on success.
use crate::adapters::{self, AdapterEnv, TargetPaths};
use crate::error::{CoreError, Result};
use crate::mcp_config;
use crate::model::{Agent, AgentScope, PackageKind, PackageSource, State};
use crate::plugins;
use crate::state::{self, IcydogPaths};
use crate::store;
use serde_json::{Map, Value};
use std::collections::BTreeMap;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Default)]
struct Originals {
    skills: BTreeMap<String, PathBuf>,
    mcps: Map<String, Value>,
}

pub(crate) fn restore(env: &AdapterEnv, state: &mut State) -> Result<()> {
    // Include clients no longer detected, even if their agent was deleted.
    // Only global targets can have originals: refresh never adopts projects.
    for client in adapters::supported_clients() {
        let agent = adapters::global_agent(client);
        if let Some(saved) = state.original_plugins.get(*client)
            && *client == adapters::CLIENT_CODEX
        {
            // Versions through 0.1.8 also allowed toggling built-in components.
            plugins::restore_codex_switches(env, saved)?;
        } else if let Some(saved) = state.original_plugins.get(*client) {
            let mut current = plugins::local_list(env, &agent)?;
            for (id, enabled) in saved {
                if current
                    .plugins
                    .iter()
                    .any(|p| &p.id == id && p.enabled != *enabled)
                {
                    current = plugins::set_enabled(env, &agent, id, *enabled)?;
                }
            }
        }
        let registered = state.agents.get(&format!("{client}:global"));
        for mut target in adapters::target_paths(env, &agent)? {
            if let Some(dir) = target.managed_shared_dir(state)? {
                let originals = original_skills(env, state, adapters::CODEX_SHARED, dir)?;
                restore_skills(env, dir, &originals)?;
            }
            for native in mcp_config::cleanup_targets(&target.mcp) {
                target.mcp = native;
                let originals = originals_for(env, state, &target)?;
                restore_target(env, state, &target, originals, registered)?;
            }
        }
    }
    for agent in state
        .agents
        .values()
        .filter(|a| a.scope == AgentScope::Project)
    {
        let Some(root) = agent.target.as_deref().map(Path::new) else {
            continue;
        };
        if !root.try_exists()? {
            continue;
        }
        // Cleanup is independent of current project trust or registry status.
        // target_paths also guards against treating the Codex user config as
        // a project config when the project is the user's home.
        for target in adapters::target_paths(env, agent)? {
            restore_target(env, state, &target, Originals::default(), Some(agent))?;
        }
        clear_excludes(root)?;
    }
    // Completed targets are idempotent on retry. Keep all restoration records
    // and bindings intact until every native write and Git cleanup succeeded.
    for agent in state.agents.values_mut() {
        agent.configs.clear();
    }
    state.apply_errors.clear();
    state.adopted_skills.clear();
    state.adopted_mcps.clear();
    state.original_plugins.clear();
    state.legacy_packages.clear();
    Ok(())
}

/// Preserve the pre-cleanup records offline. Once this checkpoint is saved,
/// interrupted directory moves can resume without touching any client again.
pub(crate) fn archive(paths: &IcydogPaths, state: &mut State) -> Result<()> {
    let id = timestamp() as i64;
    let backup = paths.root.join(format!("uninstalled-{id}"));
    fs::create_dir(&backup)?;
    state::atomic_write(&backup.join("state.toml"), &fs::read(paths.state_file())?)?;
    *state = State {
        uninstall_prepared: true,
        pending_archive: Some(id),
        ..State::default()
    };
    state::save_state_to(paths, state)?;
    finish_archive(paths, state)
}

pub(crate) fn finish_archive(paths: &IcydogPaths, state: &mut State) -> Result<()> {
    let Some(id) = state.pending_archive else {
        return Ok(());
    };
    let backup = paths.root.join(format!("uninstalled-{id}"));
    if !state.uninstall_prepared
        || !backup.is_dir()
        || backup.is_symlink()
        || !backup.join("state.toml").is_file()
    {
        return Err(CoreError::msg("missing or invalid uninstall backup"));
    }
    for name in ["store", "original-skills", "ui-layout.json"] {
        let from = paths.root.join(name);
        let to = backup.join(name);
        if from.try_exists()? {
            if to.try_exists()? || to.is_symlink() {
                return Err(CoreError::msg(format!("backup already contains {name}")));
            }
            fs::rename(from, to)?;
        }
    }
    state.pending_archive = None;
    state::save_state_to(paths, state)
}

fn timestamp() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos()
}

fn originals_for(env: &AdapterEnv, state: &State, target: &TargetPaths) -> Result<Originals> {
    let mut originals = Originals {
        skills: original_skills(env, state, target.client, &target.skill_dir)?,
        mcps: Map::new(),
    };
    let origin = adapters::mcp_origin_key(target.client, &target.mcp);
    if let Some(mcps) = state.adopted_mcps.get(&origin) {
        for (key, raw) in mcps {
            store::validate_package_name(key)?;
            originals.mcps.insert(key.clone(), serde_json::from_str(raw)?);
        }
    }
    legacy_originals(env, state, target, &mut originals)?;
    Ok(originals)
}

fn original_skills(
    env: &AdapterEnv,
    state: &State,
    origin: &str,
    dir: &Path,
) -> Result<BTreeMap<String, PathBuf>> {
    let mut originals = BTreeMap::new();
    let saved = env.paths.root.join("original-skills").join(origin);
    let mut edited_packages = BTreeMap::new();
    if let Some(skills) = state.adopted_skills.get(origin) {
        for (name, package) in skills {
            store::validate_package_name(name)?;
            store::validate_package_name(package)?;
            let mut source = saved.join(name);
            let current = env.paths.store_dir().join(package);
            // A direct edit through the managed link changes the snapshot but
            // not its recorded digest. Preserve that edit. A normal package
            // update records a new digest, so restore the saved original.
            if !edited_packages.contains_key(package)
                && let Some(record) = state.packages.get(package)
                && record.kind == PackageKind::Skill
                && !record.digest.is_empty()
                && current.is_dir()
            {
                let edited: BTreeMap<String, PathBuf> =
                    if store::digest_dir(&current)? != record.digest {
                        store::skill_entries(&current, package)?
                            .into_iter()
                            .collect()
                    } else {
                        BTreeMap::new()
                    };
                edited_packages.insert(package.clone(), edited);
            }
            if let Some(edited) = edited_packages
                .get(package)
                .and_then(|items| items.get(name))
            {
                let path = dir.join(name);
                // A retry after a later target failed sees a physical copy
                // instead of the original link to the edited snapshot.
                if adapters::managed_link_target(&path, &env.paths.store_dir())
                    == Some(fs::canonicalize(edited)?)
                    || same_skill(&path, edited)?
                {
                    source = edited.clone();
                }
            }
            originals.insert(name.clone(), source);
        }
    }
    Ok(originals)
}

// v0.1.2 stored the original local path (the first skill for bundles).
// Registry lookup could replace it with a GitHub source without a commit.
// A real Git import has a commit. Never infer ownership from all bindings:
// a later distribution to a second client is indistinguishable from adoption.
fn legacy_originals(
    env: &AdapterEnv,
    state: &State,
    target: &TargetPaths,
    originals: &mut Originals,
) -> Result<()> {
    for name in &state.legacy_packages {
        let Some(package) = state.packages.get(name) else {
            continue;
        };
        if name == adapters::SELF_MCP_PACKAGE {
            continue;
        }
        let original = match &package.source {
            PackageSource::Local { path } => {
                let path = Path::new(path);
                match package.kind {
                    PackageKind::Skill => path.parent() == Some(target.skill_dir.as_path()),
                    PackageKind::Mcp => path == target.mcp.path,
                }
            }
            PackageSource::Github { .. } if package.commit.is_none() => {
                let mut bound = state.agents.values().filter(|agent| {
                    agent.scope == AgentScope::Global
                        && agent.configs.iter().any(|key| {
                            state
                                .configs
                                .get(key)
                                .is_some_and(|cfg| &cfg.package == name)
                        })
                });
                bound
                    .next()
                    .is_some_and(|agent| agent.client == target.client)
                    && bound.next().is_none()
            }
            _ => false,
        };
        if !original {
            continue;
        }
        store::validate_package_name(name)?;
        let dir = env.paths.store_dir().join(name);
        match package.kind {
            PackageKind::Skill => {
                for (skill, source) in store::skill_entries(&dir, name)? {
                    store::validate_package_name(&skill)?;
                    originals.skills.entry(skill).or_insert(source);
                }
            }
            PackageKind::Mcp if !originals.mcps.contains_key(name) => {
                let manifest = store::mcp_manifest(&dir)?;
                let entry = mcp_config::render_entry(target.mcp.style, name, &manifest)?;
                originals.mcps.insert(name.clone(), entry);
            }
            PackageKind::Mcp => {}
        }
    }
    Ok(())
}

fn restore_target(
    env: &AdapterEnv,
    state: &State,
    target: &TargetPaths,
    originals: Originals,
    agent: Option<&Agent>,
) -> Result<()> {
    let native = &target.mcp;
    let old = match mcp_config::read_entries(native) {
        Ok(entries) => entries,
        Err(err) => {
            // A broken, unrelated client's file should not block an uninstall.
            // A saved original, a binding or evidence of a stale managed entry
            // makes the failure relevant: leave the state available for retry.
            let bound = agent.is_some_and(|a| {
                a.configs.iter().any(|key| {
                    state
                        .configs
                        .get(key)
                        .and_then(|cfg| state.packages.get(&cfg.package))
                        .is_some_and(|pkg| pkg.kind == PackageKind::Mcp)
                })
            });
            let managed = fs::read_to_string(&native.path).is_ok_and(|text| {
                text.contains(adapters::MCP_KEY_PREFIX)
                    || (state.packages.contains_key(adapters::SELF_MCP_PACKAGE)
                        && text.contains(adapters::SELF_MCP_KEY))
            });
            if !originals.mcps.is_empty()
                || bound
                || managed
                || state
                    .created_paths
                    .contains(&store::path_string(&native.path))
            {
                return Err(err);
            }
            None
        }
    };
    let mut entries = old.clone().unwrap_or_default();
    for (key, original) in originals.mcps {
        if entries.get(&key).is_some_and(|value| value != &original) {
            return Err(CoreError::msg(format!(
                "refusing to overwrite existing MCP entry {key} in {}",
                native.path.display()
            )));
        }
        // A crash can occur after take_over_mcp rewrote the key but before
        // the package reached state.toml. In that case the persisted native
        // original still proves exactly which value refresh would have written.
        if !state.packages.contains_key(&key) && key != adapters::SELF_MCP_KEY {
            let managed = adapters::mcp_key_for(&key);
            let projected = mcp_config::parse_entry(native.style, &original);
            if let Some(current) = entries.get(&managed)
                && mcp_config::render_entry(native.style, &managed, &projected)
                    .is_ok_and(|expected| expected == *current)
            {
                entries.remove(&managed);
            }
        }
        entries.insert(key, original);
    }
    // A name alone is not proof of ownership. Preserve custom self entries,
    // unknown prefixed keys and managed entries edited outside icydog.
    if let Some(previous) = &old {
        for (key, existing) in previous {
            let package = if key == adapters::SELF_MCP_KEY {
                adapters::SELF_MCP_PACKAGE
            } else if let Some(name) = key.strip_prefix(adapters::MCP_KEY_PREFIX) {
                name
            } else {
                continue;
            };
            if state
                .packages
                .get(package)
                .is_some_and(|item| item.kind == PackageKind::Mcp)
                && adapters::mcp_key_for(package) == *key
            {
                store::validate_package_name(package)?;
                let manifest = store::mcp_manifest(&env.paths.store_dir().join(package))?;
                let matches = |entry: &Value| {
                    mcp_config::render_entry(native.style, key, entry)
                        .is_ok_and(|expected| expected == *existing)
                };
                if matches(&manifest)
                    || (key == adapters::SELF_MCP_KEY
                        && matches(&adapters::scoped_self(manifest, target.client)))
                {
                    entries.remove(key);
                }
            }
        }
    }
    restore_skills(env, &target.skill_dir, &originals.skills)?;
    let changed = old
        .as_ref()
        .map_or(!entries.is_empty(), |previous| previous != &entries);
    if changed && (old.is_some() || native.path.parent().is_some_and(Path::is_dir)) {
        // Do not overwrite edits made by a client while copying skill trees.
        if mcp_config::read_entries(native)? != old {
            return Err(CoreError::msg(format!(
                "MCP config changed during restore: {}",
                native.path.display()
            )));
        }
        mcp_config::write_entries(native, old.as_ref(), &entries)?;
    }
    Ok(())
}

fn restore_skills(env: &AdapterEnv, dir: &Path, skills: &BTreeMap<String, PathBuf>) -> Result<()> {
    // Unbinding can remove an empty skills directory. Recreate that one leaf
    // only if a saved original needs it and the client root still exists.
    if !skills.is_empty()
        && !dir.try_exists()?
        && dir.parent().is_some_and(Path::is_dir)
    {
        fs::create_dir(dir)?;
    }
    if dir.try_exists()? {
        let store_dir = env.paths.store_dir();
        for (name, source) in skills {
            restore_skill(&dir.join(name), source, &store_dir)?;
        }
        for entry in fs::read_dir(dir)? {
            let path = entry?.path();
            if adapters::managed_link_target(&path, &store_dir).is_some() {
                adapters::remove_dir_link(&path)?;
            }
        }
    }
    Ok(())
}

fn same_skill(path: &Path, source: &Path) -> Result<bool> {
    Ok(path.is_dir()
        && !path.is_symlink()
        && store::digest_dir(path)? == store::digest_dir(source)?)
}

fn restore_skill(path: &Path, source: &Path, store_dir: &Path) -> Result<()> {
    // Refresh persists the adoption record before moving the user's folder.
    // A crash between those steps leaves the original in place.
    if !source.try_exists()? && !path.is_symlink() && store::is_skill_dir(path) {
        return Ok(());
    }
    if !store::is_skill_dir(source) || !store::can_adopt_skill(source) {
        return Err(CoreError::msg(format!(
            "missing or unsafe original skill: {}",
            source.display()
        )));
    }
    let link = adapters::managed_link_target(path, store_dir);
    if link.is_none() && fs::symlink_metadata(path).is_ok() {
        if same_skill(path, source)? {
            return Ok(()); // Already restored by an earlier attempt.
        }
        return Err(CoreError::msg(format!(
            "refusing to overwrite existing skill: {}",
            path.display()
        )));
    }
    // Stage beside the destination: the backup can be on another volume.
    let parent = path
        .parent()
        .ok_or_else(|| CoreError::msg("invalid skill path"))?;
    let staged = parent.join(format!(
        ".icydog-restore-{}-{}",
        std::process::id(),
        timestamp()
    ));
    fs::create_dir(&staged)?;
    let result = (|| -> Result<()> {
        store::copy_source_tree(source, &staged)?;
        if link != adapters::managed_link_target(path, store_dir)
            || (link.is_none() && fs::symlink_metadata(path).is_ok())
        {
            return Err(CoreError::msg(format!(
                "skill changed during restore: {}",
                path.display()
            )));
        }
        if link.is_some() {
            adapters::remove_dir_link(path)?;
        }
        if let Err(err) = fs::rename(&staged, path) {
            if let Some(original) = link {
                let _ = adapters::create_dir_link(&original, path);
            }
            return Err(err.into());
        }
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_dir_all(staged);
    }
    result
}

// Use the marker pairs, not just currently existing links: a previous failure
// or a manual deletion may already have removed the link. The shared writer
// verifies the following rule matches exactly and preserves unrelated bytes.
fn clear_excludes(project: &Path) -> Result<()> {
    let git = project.join(".git");
    let git_dir = if git.is_file() {
        let text = fs::read_to_string(&git)?;
        let Some(path) = text.trim().strip_prefix("gitdir:") else {
            return Ok(());
        };
        project.join(path.trim())
    } else {
        git
    };
    let bytes = match fs::read(git_dir.join("info/exclude")) {
        Ok(bytes) => bytes,
        Err(err) if err.kind() == ErrorKind::NotFound => return Ok(()),
        Err(err) => return Err(err.into()),
    };
    let remove: Vec<_> = bytes
        .split(|b| *b == b'\n')
        .enumerate()
        .filter_map(|(i, line)| {
            let line = if i == 0 {
                line.strip_prefix(b"\xef\xbb\xbf").unwrap_or(line)
            } else {
                line
            };
            let raw = line.trim_ascii_end().strip_prefix(b"# icydog: ")?;
            let rule = std::str::from_utf8(raw).ok()?;
            let (dir, name) = rule.rsplit_once('/')?;
            if !matches!(
                dir,
                "/.claude/skills" | "/.kimi-code/skills" | "/.agents/skills"
            ) || name.is_empty()
            {
                return None;
            }
            Some(rule.to_owned())
        })
        .collect();
    if !remove.is_empty() {
        adapters::update_project_exclude(project, &[], &remove)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::{CLIENT_CLAUDE, CLIENT_KIMI};
    use crate::model::Package;
    use serde_json::json;

    fn write_skill(dir: &Path, text: &str) {
        fs::create_dir_all(dir).unwrap();
        fs::write(dir.join("SKILL.md"), text).unwrap();
    }

    fn original_skill(env: &AdapterEnv, state: &mut State, client: &str) {
        write_skill(
            &env.paths
                .root
                .join("original-skills")
                .join(client)
                .join("design"),
            "original",
        );
        state
            .adopted_skills
            .entry(client.into())
            .or_default()
            .insert("design".into(), "design".into());
    }

    #[test]
    fn restores_unbound_skill_under_existing_root_and_ignores_unrelated_broken_mcp() {
        let tmp = tempfile::tempdir().unwrap();
        let env = AdapterEnv::for_test(tmp.path());
        let mut state = State::default();
        original_skill(&env, &mut state, CLIENT_CLAUDE);
        original_skill(&env, &mut state, CLIENT_KIMI);
        fs::create_dir(env.home.join(".claude")).unwrap();
        fs::create_dir(env.home.join(".gemini")).unwrap();
        let malformed = env.home.join(".gemini/settings.json");
        fs::write(&malformed, "not json").unwrap();
        restore(&env, &mut state).unwrap();
        assert_eq!(
            fs::read_to_string(env.home.join(".claude/skills/design/SKILL.md")).unwrap(),
            "original"
        );
        assert!(!env.home.join(".kimi-code").exists());
        assert_eq!(fs::read_to_string(malformed).unwrap(), "not json");
        assert!(state.adopted_skills.is_empty());
        state::save_state_to(&env.paths, &state).unwrap();
        archive(&env.paths, &mut state).unwrap();
        finish_archive(&env.paths, &mut state).unwrap();
        assert!(!env.paths.root.join("original-skills").exists());
    }

    #[test]
    fn edited_skill_survives_retry_after_a_different_client_conflicts() {
        let tmp = tempfile::tempdir().unwrap();
        let env = AdapterEnv::for_test(tmp.path());
        let mut state = State::default();
        original_skill(&env, &mut state, CLIENT_KIMI);
        let dir = env.paths.store_dir().join("design");
        write_skill(&dir, "original");
        let skill = env.home.join(".kimi-code/skills/design");
        state.packages.insert(
            "design".into(),
            Package {
                kind: PackageKind::Skill,
                source: PackageSource::Local {
                    path: store::path_string(&skill),
                },
                commit: None,
                digest: store::digest_dir(&dir).unwrap(),
            },
        );
        adapters::create_dir_link(&dir, &skill).unwrap();
        fs::write(skill.join("SKILL.md"), "user edit").unwrap();
        let file = env.home.join(".claude.json");
        let user = r#"{"mcpServers":{"demo":{"command":"custom"}}}"#;
        fs::write(&file, user).unwrap();
        state
            .adopted_mcps
            .entry(CLIENT_CLAUDE.into())
            .or_default()
            .insert("demo".into(), json!({"command":"original"}).to_string());

        assert!(restore(&env, &mut state).is_err());
        assert_eq!(fs::read_to_string(&file).unwrap(), user);
        assert!(!state.adopted_skills.is_empty());
        assert!(!skill.is_symlink());
        fs::write(&file, "{}").unwrap();
        restore(&env, &mut state).unwrap();
        assert_eq!(
            fs::read_to_string(skill.join("SKILL.md")).unwrap(),
            "user edit"
        );
        let doc: Value = serde_json::from_slice(&fs::read(file).unwrap()).unwrap();
        assert_eq!(doc["mcpServers"]["demo"]["command"], "original");
    }

    #[test]
    fn interrupted_adoption_restores_native_options_without_a_package_record() {
        let tmp = tempfile::tempdir().unwrap();
        let env = AdapterEnv::for_test(tmp.path());
        let mut state = State::default();
        let client = adapters::CLIENT_OPENCODE;
        let native = adapters::global_mcp_target(&env, client).unwrap();
        let original = json!({"type":"local","command":["demo"],"enabled":false,"timeout":600});
        state
            .adopted_mcps
            .entry(client.into())
            .or_default()
            .insert("demo".into(), original.to_string());
        let managed = mcp_config::render_entry(
            native.style,
            "icydog-demo",
            &mcp_config::parse_entry(native.style, &original),
        )
        .unwrap();
        let mut entries = Map::new();
        entries.insert("icydog-demo".into(), managed);
        mcp_config::write_entries(&native, None, &entries).unwrap();
        restore(&env, &mut state).unwrap();
        let entries = mcp_config::read_entries(&native).unwrap().unwrap();
        assert_eq!(entries.get("demo"), Some(&original));
        assert!(!entries.contains_key("icydog-demo"));
    }

    #[test]
    fn restores_each_native_format_without_cloning_to_new_bindings() {
        let tmp = tempfile::tempdir().unwrap();
        let env = AdapterEnv::for_test(tmp.path());
        let mut state = State::default();
        let dir = env.paths.store_dir().join("demo");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("mcp.toml"), "command = 'server'\n").unwrap();
        let manifest = store::mcp_manifest(&dir).unwrap();
        let mut expected = Vec::new();
        state.packages.insert(
            "demo".into(),
            Package {
                kind: PackageKind::Mcp,
                source: PackageSource::Command {
                    command: "server".into(),
                },
                commit: None,
                digest: store::digest_dir(&dir).unwrap(),
            },
        );
        for client in adapters::supported_clients() {
            let native = adapters::global_mcp_target(&env, client).unwrap();
            let mut entries = Map::new();
            let managed = mcp_config::render_entry(native.style, "icydog-demo", &manifest).unwrap();
            entries.insert("icydog-demo".into(), managed);
            mcp_config::write_entries(&native, None, &entries).unwrap();
            // The first client only received an additional binding after adoption.
            if *client != CLIENT_KIMI {
                let original = mcp_config::render_entry(native.style, "demo", &manifest).unwrap();
                for profile in mcp_config::cleanup_targets(&native) {
                    state
                        .adopted_mcps
                        .entry(adapters::mcp_origin_key(client, &profile))
                        .or_default()
                        .insert("demo".into(), original.to_string());
                }
                expected.push((native, Some(original)));
            } else {
                expected.push((native, None));
            }
        }
        restore(&env, &mut state).unwrap();
        for (native, original) in expected {
            let entries = mcp_config::read_entries(&native)
                .unwrap()
                .unwrap_or_default();
            assert_eq!(
                entries.get("demo"),
                original.as_ref(),
                "{}",
                native.path.display()
            );
            assert!(
                !entries.contains_key("icydog-demo"),
                "{}",
                native.path.display()
            );
        }
    }

    #[test]
    fn legacy_source_identifies_original_client_not_project_or_later_global_target() {
        let tmp = tempfile::tempdir().unwrap();
        let env = AdapterEnv::for_test(tmp.path());
        let mut state = State::default();
        let project = tmp.path().join("site");
        let original = env.home.join(".claude/skills/design");
        let secondary = env.home.join(".kimi-code/skills/design");
        let project_skill = project.join(".agents/skills/design");
        let snapshot = env.paths.store_dir().join("design");
        write_skill(&snapshot, "legacy");
        for path in [&original, &secondary, &project_skill] {
            adapters::create_dir_link(&snapshot, path).unwrap();
        }
        let original_file = env.home.join(".claude.json");
        for (name, source, kind) in [
            ("design", &original, PackageKind::Skill),
            ("demo", &original_file, PackageKind::Mcp),
        ] {
            state.legacy_packages.insert(name.into());
            state.packages.insert(
                name.into(),
                Package {
                    kind,
                    source: PackageSource::Local {
                        path: store::path_string(source),
                    },
                    commit: None,
                    digest: String::new(),
                },
            );
        }
        let dir = env.paths.store_dir().join("demo");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("mcp.toml"), "command = 'legacy'\n").unwrap();
        let project_file = project.join(".mcp.json");
        for file in [&original_file, &project_file] {
            fs::write(
                file,
                r#"{"mcpServers":{"icydog-demo":{"command":"legacy"}}}"#,
            )
            .unwrap();
        }
        let edited = env.home.join(".kimi-code/mcp.json");
        let user = r#"{"mcpServers":{"icydog-demo":{"command":"edited"},"other":{}}}"#;
        fs::write(&edited, user).unwrap();
        state.agents.insert(
            "site".into(),
            Agent {
                scope: AgentScope::Project,
                client: adapters::CLIENT_ALL.into(),
                target: Some(store::path_string(&project)),
                configs: vec!["demo".into()],
            },
        );
        restore(&env, &mut state).unwrap();
        assert!(!original.is_symlink());
        assert_eq!(
            fs::read_to_string(original.join("SKILL.md")).unwrap(),
            "legacy"
        );
        assert!(!secondary.exists() && !project_skill.exists());
        assert!(snapshot.is_dir());
        let raw: Value = serde_json::from_slice(&fs::read(original_file).unwrap()).unwrap();
        assert_eq!(raw["mcpServers"], json!({"demo":{"command":"legacy"}}));
        assert_eq!(fs::read_to_string(edited).unwrap(), user);
        let remaining: Value = serde_json::from_slice(&fs::read(project_file).unwrap()).unwrap();
        assert_eq!(remaining, json!({"mcpServers":{}}));
        assert!(state.agents["site"].configs.is_empty());
        assert!(state.legacy_packages.is_empty());
    }

    #[test]
    fn removes_stale_git_markers_after_manual_link_deletion_but_preserves_user_rules() {
        let tmp = tempfile::tempdir().unwrap();
        let project = tmp.path().join("project");
        let git = tmp.path().join("git");
        fs::create_dir_all(git.join("info")).unwrap();
        fs::create_dir(&project).unwrap();
        fs::write(project.join(".git"), "gitdir: ../git\n").unwrap();
        let exclude = git.join("info/exclude");
        let existing = b"\xef\xbb\xbf/.agents/skills/user\r\n# icydog: /unrelated\n/unrelated\n";
        fs::write(&exclude, existing).unwrap();
        adapters::update_project_exclude(&project, &["/.agents/skills/demo".into()], &[]).unwrap();
        clear_excludes(&project).unwrap();
        assert_eq!(fs::read(&exclude).unwrap(), existing);
    }
}
