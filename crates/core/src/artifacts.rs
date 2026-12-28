//! Track only the containers that apply created. A path in state.toml is
//! provenance, never authority to remove an arbitrary file or directory.
use crate::adapters::{self, AdapterEnv, TargetPaths};
use crate::error::Result;
use crate::mcp_config::{self, FileKind, SectionStatus};
use crate::model::{Agent, AgentScope, State};
use crate::{state, store};
use std::collections::BTreeMap;
use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Component, Path, PathBuf};

#[derive(Clone, Copy)]
enum Artifact {
    Directory,
    Config(FileKind),
}

// Check parents before the leaf. A symlink (including a junction) or an
// unreadable component is not evidence that a path was absent before apply.
enum Status {
    Absent,
    Present(fs::Metadata),
    Skip,
}

fn inspect(path: &Path) -> io::Result<Status> {
    if !path.is_absolute() || path.components().any(|c| c == Component::ParentDir) {
        return Ok(Status::Skip);
    }
    let mut part = PathBuf::new();
    for component in path.components() {
        part.push(component);
        if !matches!(component, Component::Normal(_)) {
            continue;
        }
        let meta = match fs::symlink_metadata(&part) {
            Ok(meta) => meta,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Status::Absent),
            Err(e) => return Err(e),
        };
        if meta.file_type().is_symlink() {
            return Ok(Status::Skip);
        }
        if part == path {
            return Ok(Status::Present(meta));
        }
        if !meta.is_dir() {
            return Ok(Status::Skip);
        }
    }
    Ok(Status::Skip)
}

fn add_target(
    env: &AdapterEnv,
    target: TargetPaths,
    project: Option<&Path>,
    paths: &mut BTreeMap<PathBuf, Artifact>,
) {
    let Some(client) = target.skill_dir.parent() else {
        return;
    };
    let boundary = project.unwrap_or(client);
    // A global root can be overridden by a user-supplied environment variable.
    // Never walk upwards from it or touch shared roots such as .config, AppData
    // or the project directory. Include only dedicated client directories.
    if project.is_none() {
        let relative = client.strip_prefix(&env.home).ok();
        if let Some(relative) = relative {
            for dir in [
                ".claude",
                ".kimi-code",
                ".codex",
                ".gemini",
                ".gemini/config",
                ".grok",
                ".config/opencode",
                ".hermes",
                "AppData/Local/hermes",
                ".pi",
                ".pi/agent",
                ".minimax",
                ".dsh",
                ".omp",
                ".omp/agent",
                ".zcode",
            ] {
                if relative.starts_with(dir) {
                    paths.insert(env.home.join(dir), Artifact::Directory);
                }
            }
        }
    }
    let mut directory = |path: &Path| {
        for ancestor in path.ancestors() {
            if ancestor == boundary || !ancestor.starts_with(boundary) {
                break;
            }
            paths.insert(ancestor.to_path_buf(), Artifact::Directory);
        }
    };
    directory(&target.skill_dir);
    let native = &target.mcp;
    let mut files = vec![native.path.clone()];
    // DSH always writes web and desktop. Its other profiles must already
    // exist to be updated, so they cannot have been created by apply.
    if native.kind == FileKind::DshProfiles {
        files.push(client.join("profiles/desktop/cordis.patch.yml"));
    }
    for path in &files {
        if let Some(parent) = path.parent() {
            directory(parent);
        }
    }
    for path in files {
        paths.insert(path, Artifact::Config(native.kind));
    }
}

fn candidates<'a>(
    env: &AdapterEnv,
    agents: impl Iterator<Item = &'a Agent>,
) -> BTreeMap<PathBuf, Artifact> {
    let mut paths = BTreeMap::new();
    let mut protected = vec![
        env.home.as_path(),
        env.real_home.as_path(),
        env.paths.root.as_path(),
    ];
    for agent in agents {
        let project = if agent.scope == AgentScope::Project {
            let Some(path) = agent.target.as_deref().map(Path::new) else {
                continue;
            };
            protected.push(path);
            Some(path)
        } else {
            None
        };
        if let Ok(targets) = adapters::target_paths(env, agent) {
            for target in targets {
                add_target(env, target, project, &mut paths);
            }
        }
    }
    // An otherwise legal client directory can itself be a registered project.
    let normalized = |path: &Path| {
        let text = store::path_string(path);
        if cfg!(any(windows, target_os = "macos")) {
            PathBuf::from(text.to_lowercase())
        } else {
            PathBuf::from(text)
        }
    };
    let protected: Vec<_> = protected.into_iter().map(normalized).collect();
    paths.retain(|path, _| {
        let candidate = normalized(path);
        !protected.iter().any(|root| root.starts_with(&candidate))
    });
    paths
}

pub(crate) enum Missing {
    Path(PathBuf),
    Section(PathBuf, FileKind, SectionStatus),
}

pub(crate) fn absent<'a>(
    env: &AdapterEnv,
    agents: impl Iterator<Item = &'a Agent>,
) -> Vec<Missing> {
    candidates(env, agents)
        .into_iter()
        .filter_map(|(path, artifact)| match (inspect(&path).ok()?, artifact) {
            (Status::Absent, _) => Some(Missing::Path(path)),
            (Status::Present(meta), Artifact::Config(kind)) if meta.is_file() => {
                let status = mcp_config::section_status(&path, kind)?;
                (status != SectionStatus::Present).then_some(Missing::Section(path, kind, status))
            }
            _ => None,
        })
        .collect()
}

pub(crate) fn remember(env: &AdapterEnv, state: &mut State, missing: Vec<Missing>) -> Result<()> {
    let mut changed = false;
    for item in missing {
        // A failed client can leave its paths inaccessible. Its apply error
        // is reported separately. Keep recording the successful clients.
        match item {
            Missing::Path(path) => {
                if let Ok(Status::Present(meta)) = inspect(&path)
                    && (meta.is_file() || meta.is_dir())
                {
                    changed |= state.created_paths.insert(store::path_string(&path));
                }
            }
            Missing::Section(path, kind, before) => {
                if let Ok(Status::Present(meta)) = inspect(&path)
                    && meta.is_file()
                    && mcp_config::section_status(&path, kind) == Some(SectionStatus::Present)
                {
                    let key = store::path_string(&path);
                    // Preserve a ZCode mcp object that existed before mcp.servers.
                    let key = if before == SectionStatus::MissingServers {
                        format!("mcp.servers:{key}")
                    } else {
                        key
                    };
                    changed |= state.created_sections.insert(key);
                }
            }
        }
    }
    if changed {
        state::save_state_to(&env.paths, state)?;
    }
    Ok(())
}

// Only accept the exact empty skeletons emitted by the native writers, apart
// from surrounding whitespace. Parsing then reserializing JSONC, TOML or YAML
// could discard user comments, duplicate keys or other meaningful edits.
fn empty_config(kind: FileKind, bytes: &[u8]) -> bool {
    let tokens: &[&[u8]] = match kind {
        FileKind::JsonMcpServers => &[b"{", br#""mcpServers""#, b":", b"{", b"}", b"}"],
        FileKind::OpenCodeJson => &[b"{", br#""mcp""#, b":", b"{", b"}", b"}"],
        FileKind::ZCodeJson => &[
            b"{",
            br#""mcp""#,
            b":",
            b"{",
            br#""servers""#,
            b":",
            b"{",
            b"}",
            b"}",
            b"}",
        ],
        FileKind::TomlMcpServers => &[b"[mcp_servers]"],
        FileKind::HermesYaml => &[b"mcp_servers:", b"{}"],
        FileKind::DshProfiles | FileKind::DshProfile => &[b"[]"],
    };
    tokens
        .iter()
        .try_fold(bytes, |rest, &token| {
            rest.trim_ascii_start().strip_prefix(token)
        })
        .is_some_and(|rest| rest.trim_ascii().is_empty())
}

pub(crate) fn cleanup(env: &AdapterEnv, state: &mut State) -> Result<()> {
    if state.created_paths.is_empty() && state.created_sections.is_empty() {
        return Ok(());
    }
    let global: Vec<_> = adapters::supported_clients()
        .iter()
        .map(|client| adapters::global_agent(client))
        .collect();
    let projects = state
        .agents
        .values()
        .filter(|agent| agent.scope == AgentScope::Project);
    let paths = candidates(env, global.iter().chain(projects));
    // Reverse path order puts each file/child before its parent. On I/O
    // failure retain the records for retry, including already absent paths.
    for (path, kind) in paths.into_iter().rev() {
        let key = store::path_string(&path);
        let created = state.created_paths.contains(&key);
        let section = state.created_sections.contains(&key);
        let nested = matches!(kind, Artifact::Config(FileKind::ZCodeJson))
            && state
                .created_sections
                .contains(&format!("mcp.servers:{key}"));
        if !created && !section && !nested {
            continue;
        }
        let Status::Present(meta) = inspect(&path)? else {
            continue;
        };
        let result = match kind {
            Artifact::Directory if created && meta.is_dir() => fs::remove_dir(&path),
            Artifact::Config(format) if meta.is_file() => {
                if created && meta.len() < 4096 && empty_config(format, &fs::read(&path)?) {
                    fs::remove_file(&path)
                } else {
                    if section || nested {
                        mcp_config::remove_empty_section(&path, format, section)?;
                    }
                    continue;
                }
            }
            _ => continue,
        };
        if let Err(err) = result
            && !matches!(
                err.kind(),
                ErrorKind::NotFound | ErrorKind::DirectoryNotEmpty
            )
        {
            return Err(err.into());
        }
    }
    state.created_paths.clear();
    state.created_sections.clear();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Map, json};

    fn fixture() -> (tempfile::TempDir, AdapterEnv) {
        let temp = tempfile::tempdir().unwrap();
        // On macOS the system temp path may itself be a symlink.
        let root = PathBuf::from(store::path_string(&fs::canonicalize(temp.path()).unwrap()));
        let env = AdapterEnv::for_test(&root);
        (temp, env)
    }

    #[test]
    fn native_writer_skeletons_and_empty_skill_dirs_are_removed_across_clients() {
        let (_temp, env) = fixture();
        let agents: Vec<_> = adapters::supported_clients()
            .iter()
            .map(|client| adapters::global_agent(client))
            .collect();
        let missing = absent(&env, agents.iter());
        let mut state = State::default();
        let mut written = Vec::new();
        for agent in &agents {
            for target in adapters::target_paths(&env, agent).unwrap() {
                fs::create_dir_all(&target.skill_dir).unwrap();
                written.push(target.skill_dir);
                let native = target.mcp;
                let key = "icydog-test";
                let entry = mcp_config::render_entry(native.style, key, &json!({"command":"test"}))
                    .unwrap();
                let mut entries = Map::new();
                entries.insert(key.into(), entry);
                mcp_config::write_entries(&native, None, &entries).unwrap();
                written.push(native.path.clone());
                if native.kind == FileKind::DshProfiles {
                    written.push(
                        env.home
                            .join(".dsh")
                            .join("profiles/desktop/cordis.patch.yml"),
                    );
                }
                mcp_config::write_entries(&native, Some(&entries), &Map::new()).unwrap();
            }
        }
        remember(&env, &mut state, missing).unwrap();
        let mut reloaded = state::load_state_from(&env.paths).unwrap();
        for path in &written {
            assert!(
                reloaded.created_paths.contains(&store::path_string(path)),
                "{}",
                path.display()
            );
        }
        cleanup(&env, &mut reloaded).unwrap();
        for path in written {
            assert!(!path.exists(), "left {}", path.display());
        }
        assert!(reloaded.created_paths.is_empty());
        assert!(env.home.is_dir() && env.paths.root.is_dir());
        cleanup(&env, &mut reloaded).unwrap();
    }

    #[test]
    fn only_sections_added_to_existing_files_are_removed() {
        for (client, original, owned) in [
            (adapters::CLIENT_CLAUDE, r#"{"keep":true}"#, true),
            (adapters::CLIENT_CLAUDE, r#"{"mcpServers":{}}"#, false),
            (adapters::CLIENT_CODEX, "model = 'keep' # original\n", true),
            (adapters::CLIENT_CODEX, "[mcp_servers]\n", false),
            (
                adapters::CLIENT_OPENCODE,
                "{\n// original\n\"keep\": true\n}",
                true,
            ),
            (adapters::CLIENT_OPENCODE, r#"{"mcp":{}}"#, false),
            (adapters::CLIENT_ZCODE, r#"{"keep":true}"#, true),
            (adapters::CLIENT_ZCODE, r#"{"mcp":{}}"#, true),
            (adapters::CLIENT_ZCODE, r#"{"mcp":{"servers":{}}}"#, false),
            (adapters::CLIENT_HERMES, "model: keep # original\n", true),
            (adapters::CLIENT_HERMES, "mcp_servers: {}\n", false),
        ] {
            let (_temp, env) = fixture();
            let agent = adapters::global_agent(client);
            let target = adapters::global_mcp_target(&env, client).unwrap();
            fs::create_dir_all(target.path.parent().unwrap()).unwrap();
            fs::write(&target.path, original).unwrap();
            let mut state = State::default();
            let missing = absent(&env, std::iter::once(&agent));
            let mut entries = Map::new();
            let entry =
                mcp_config::render_entry(target.style, "demo", &json!({"command":"test"})).unwrap();
            entries.insert("demo".into(), entry);
            mcp_config::write_entries(&target, Some(&Map::new()), &entries).unwrap();
            remember(&env, &mut state, missing).unwrap();
            assert_eq!(
                !state.created_sections.is_empty(),
                owned,
                "{client} {original}"
            );
            if owned {
                state = state::load_state_from(&env.paths).unwrap();
            }
            mcp_config::write_entries(&target, Some(&entries), &Map::new()).unwrap();
            cleanup(&env, &mut state).unwrap();
            assert!(state.created_sections.is_empty());
            let text = fs::read_to_string(&target.path).unwrap();
            if original.starts_with('{') {
                let parse = |value| {
                    jsonc_parser::parse_to_serde_value::<serde_json::Value>(
                        value,
                        &Default::default(),
                    )
                    .unwrap()
                };
                assert_eq!(parse(&text), parse(original), "{client} {text}");
            } else {
                assert_eq!(text.trim(), original.trim(), "{client}");
            }
            if original.contains("original") {
                assert!(text.contains("original"), "{client} {text}");
            }
        }
    }

    #[test]
    fn cleanup_leaves_edited_sections_and_unrelated_files_intact() {
        let (_temp, env) = fixture();
        let mut state = State::default();
        let mut original = Vec::new();
        for (client, text) in [
            (
                adapters::CLIENT_CLAUDE,
                r#"{"mcpServers":{"mine":{"command":"my-server"}}}"#,
            ),
            (adapters::CLIENT_OPENCODE, r#"{"mcp":{ /* note */ }}"#),
            (adapters::CLIENT_ZCODE, r#"{"mcp":{"servers":{"mine":{}}}}"#),
            (adapters::CLIENT_CODEX, "[mcp_servers] # note\n"),
            (
                adapters::CLIENT_GROK,
                "[mcp_servers.mine]\ncommand = 'my-server'\n",
            ),
            (adapters::CLIENT_HERMES, "mcp_servers: {} # note\n"),
            (
                adapters::CLIENT_KIMI,
                r#"{"mcpServers":{},"mcpServers":{}}"#,
            ),
        ] {
            let path = adapters::global_mcp_config_path(&env, client).unwrap();
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            original.push((path, text));
        }
        original.push((env.home.join("unrelated.json"), r#"{"mcpServers":{}}"#));
        for (path, text) in &original {
            fs::write(path, text).unwrap();
            state.created_sections.insert(store::path_string(path));
        }
        cleanup(&env, &mut state).unwrap();
        for (path, text) in original {
            assert_eq!(
                fs::read_to_string(&path).unwrap(),
                text,
                "{}",
                path.display()
            );
        }
    }

    #[test]
    fn only_new_unchanged_project_artifacts_are_removed() {
        let (_temp, env) = fixture();
        // Also a global client directory: the registered project takes priority.
        let root = env.home.join(".claude");
        fs::create_dir(&root).unwrap();
        let preexisting = root.join(".mcp.json");
        fs::write(&preexisting, r#"{"mcpServers":{}}"#).unwrap();
        let mut state = State::default();
        state.agents.insert(
            "site".into(),
            Agent {
                scope: AgentScope::Project,
                client: adapters::CLIENT_ALL.into(),
                target: Some(store::path_string(&root)),
                configs: vec![],
            },
        );
        let missing = absent(&env, state.agents.values());
        let empty = root.join(".kimi-code/mcp.json");
        let edited = root.join(".codex/config.toml");
        fs::create_dir_all(empty.parent().unwrap()).unwrap();
        fs::create_dir_all(edited.parent().unwrap()).unwrap();
        fs::create_dir_all(root.join(".agents/skills")).unwrap();
        fs::write(&empty, r#"{"mcpServers":{}}"#).unwrap();
        fs::write(&edited, "[mcp_servers]\n# user note\n").unwrap();
        remember(&env, &mut state, missing).unwrap();
        assert!(
            !state
                .created_paths
                .contains(&store::path_string(&preexisting))
        );
        let other = root.join("user.json");
        fs::write(&other, r#"{"mcpServers":{}}"#).unwrap();
        for path in [&root, &other, &env.home] {
            state.created_paths.insert(store::path_string(path));
        }
        cleanup(&env, &mut state).unwrap();
        assert!(root.is_dir() && preexisting.is_file() && other.is_file());
        assert_eq!(
            fs::read_to_string(edited).unwrap(),
            "[mcp_servers]\n# user note\n"
        );
        assert!(
            !empty.exists() && !root.join(".kimi-code").exists() && !root.join(".agents").exists()
        );
    }

    #[test]
    fn a_registered_project_root_can_never_be_deleted_even_if_empty() {
        let (_temp, env) = fixture();
        let project = env.home.join(".codex");
        fs::create_dir(&project).unwrap();
        let mut state = State::default();
        state.created_paths.insert(store::path_string(&project));
        state.agents.insert(
            "project".into(),
            Agent {
                scope: AgentScope::Project,
                client: adapters::CLIENT_ALL.into(),
                target: Some(store::path_string(&project)),
                configs: vec![],
            },
        );
        cleanup(&env, &mut state).unwrap();
        assert!(project.is_dir());
    }

    #[test]
    fn symlinked_parent_cannot_redirect_cleanup() {
        let (_temp, env) = fixture();
        let parent = env.home.join(".codex");
        let outside = env.real_home.join("external");
        fs::create_dir(&outside).unwrap();
        fs::write(outside.join("config.toml"), "[mcp_servers]\n").unwrap();
        adapters::create_dir_link(&outside, &parent).unwrap();
        let agent = adapters::global_agent(adapters::CLIENT_CODEX);
        assert!(absent(&env, std::iter::once(&agent)).is_empty());
        let mut state = State::default();
        state.created_paths.insert(store::path_string(&parent));
        state
            .created_paths
            .insert(store::path_string(&parent.join("config.toml")));
        cleanup(&env, &mut state).unwrap();
        assert!(parent.is_symlink());
        assert!(outside.join("config.toml").is_file());
    }

    #[test]
    fn preserve_comments_extra_fields_and_duplicate_keys() {
        for (kind, data) in [
            (FileKind::OpenCodeJson, "{ // user\n\"mcp\":{} }"),
            (FileKind::ZCodeJson, r#"{"mcp":{"servers":{}},"ui":true}"#),
            (
                FileKind::JsonMcpServers,
                r#"{"mcpServers":{"user":{}},"mcpServers":{}}"#,
            ),
            (FileKind::TomlMcpServers, "# note\n[mcp_servers]"),
            (FileKind::HermesYaml, "mcp_servers: {} # keep"),
            (FileKind::DshProfiles, "[]\n# keep"),
        ] {
            assert!(!empty_config(kind, data.as_bytes()));
        }
    }
}
