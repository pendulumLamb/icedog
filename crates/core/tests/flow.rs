use icydog_core::adapters::AdapterEnv;
use icydog_core::error::{CoreError, Result};
use icydog_core::ops;
use std::fs;
use tempfile::TempDir;

fn make_env() -> (TempDir, AdapterEnv) {
    let tmp = tempfile::tempdir().unwrap();
    let env = AdapterEnv::for_test(tmp.path());
    (tmp, env)
}

fn write_skill(dir: &std::path::Path, name: &str) {
    fs::create_dir_all(dir).unwrap();
    fs::write(
        dir.join("SKILL.md"),
        format!("---\nname: {name}\ndescription: demo skill\n---\n\nHello\n"),
    )
    .unwrap();
}

fn offline(_: &str) -> Result<String> {
    Err(CoreError::msg("offline"))
}

fn write_mcp(dir: &std::path::Path, name: &str) {
    fs::create_dir_all(dir).unwrap();
    fs::write(
        dir.join("mcp.toml"),
        format!(
            "name = \"{name}\"\ndescription = \"demo mcp\"\ncommand = \"echo\"\nargs = [\"hello\"]\n"
        ),
    )
    .unwrap();
}

/// Mark a project as opened by the given clients so wildcard project agents
/// write to them.
fn mark_project_used(env: &AdapterEnv, project: &std::path::Path, clients: &[&str]) {
    let target =
        icydog_core::store::path_string(&project.canonicalize().unwrap()).replace('\\', "/");
    if clients.contains(&"kimi-code") {
        let dir = env.real_home.join(".kimi-code");
        fs::create_dir_all(&dir).unwrap();
        let file = dir.join("projects.json");
        let mut doc: serde_json::Value = fs::read_to_string(&file)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_else(|| serde_json::json!({ "schema_version": 2, "projects": {} }));
        if !doc.get("projects").is_some_and(serde_json::Value::is_object) {
            doc["projects"] = serde_json::json!({});
        }
        doc["projects"][target.as_str()] = serde_json::json!({ "root": target });
        fs::write(&file, serde_json::to_string(&doc).unwrap()).unwrap();
    }
    if clients.contains(&"claude-code") {
        let file = env.real_home.join(".claude.json");
        let mut doc: serde_json::Value = fs::read_to_string(&file)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_else(|| serde_json::json!({ "projects": {} }));
        if !doc.get("projects").is_some_and(serde_json::Value::is_object) {
            doc["projects"] = serde_json::json!({});
        }
        doc["projects"][target.as_str()] = serde_json::json!({});
        fs::write(&file, serde_json::to_string(&doc).unwrap()).unwrap();
    }
}

#[test]
fn local_skill_and_mcp_full_flow() {
    let (tmp, env) = make_env();
    let skill_src = tmp.path().join("src-skill");
    write_skill(&skill_src, "demo");
    let mcp_src = tmp.path().join("src-mcp");
    write_mcp(&mcp_src, "demo-mcp");
    let project = tmp.path().join("project");
    fs::create_dir_all(&project).unwrap();
    mark_project_used(&env, &project, &["claude-code", "kimi-code"]);
    fs::write(
        project.join(".mcp.json"),
        "{\n  \"mcpServers\": {\n    \"other\": { \"url\": \"https://example.com\" }\n  }\n}\n",
    )
    .unwrap();

    ops::import_package(
        &env,
        &skill_src.to_string_lossy(),
        Some("demo".to_string()),
        None,
    )
    .unwrap();
    ops::import_package(
        &env,
        &mcp_src.to_string_lossy(),
        Some("demo-mcp".to_string()),
        None,
    )
    .unwrap();
    ops::add_project_agent(&env, &project.to_string_lossy()).unwrap();
    let agent_id = format!(
        "{}:project:{}",
        icydog_core::adapters::CLIENT_ALL,
        icydog_core::store::path_string(&project.canonicalize().unwrap())
    );
    ops::create_config(&env, "demo-skill", "demo").unwrap();
    ops::bind_agent_config(&env, &agent_id, "demo-skill").unwrap();
    ops::bind_agent_config(&env, &agent_id, "demo-mcp").unwrap();

    let link = project.join(".claude").join("skills").join("demo");
    assert!(link.exists());
    assert!(fs::read_to_string(link.join("SKILL.md"))
        .unwrap()
        .contains("demo skill"));

    let mcp_doc: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(project.join(".mcp.json")).unwrap()).unwrap();
    let servers = mcp_doc["mcpServers"].as_object().unwrap();
    assert!(servers.contains_key("other"));
    assert_eq!(servers["icydog-demo-mcp"]["command"], "echo");
    assert_eq!(servers["icydog-demo-mcp"]["args"][0], "hello");

    // Binding a second config for the same package is rejected.
    ops::create_config(&env, "demo-skill-2", "demo").unwrap();
    assert!(ops::bind_agent_config(&env, &agent_id, "demo-skill-2").is_err());

    // Deleting referenced config/package is rejected.
    assert!(ops::delete_config(&env, "demo-skill").is_err());
    assert!(ops::delete_package(&env, "demo").is_err());
    // 包名在删除前校验，拒绝路径穿越式的名字。
    assert!(ops::delete_package(&env, "../escape").is_err());

    // Disabling cleans managed artifacts while preserving unmanaged entries.
    ops::set_config_enabled(&env, "demo-skill", false).unwrap();
    ops::set_config_enabled(&env, "demo-mcp", false).unwrap();
    assert!(!link.exists());
    let mcp_doc: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(project.join(".mcp.json")).unwrap()).unwrap();
    let servers = mcp_doc["mcpServers"].as_object().unwrap();
    assert!(servers.contains_key("other"));
    assert!(!servers.contains_key("icydog-demo-mcp"));

    // Re-enabling restores managed artifacts.
    ops::set_config_enabled(&env, "demo-skill", true).unwrap();
    assert!(link.exists());
}

#[test]
fn refuses_to_overwrite_unmanaged_skill_and_reports_conflict() {
    let (tmp, env) = make_env();
    let skill_src = tmp.path().join("src-skill");
    write_skill(&skill_src, "demo");
    let project = tmp.path().join("project");
    fs::create_dir_all(&project).unwrap();
    mark_project_used(&env, &project, &["claude-code", "kimi-code"]);
    ops::import_package(
        &env,
        &skill_src.to_string_lossy(),
        Some("demo".to_string()),
        None,
    )
    .unwrap();
    ops::add_project_agent(&env, &project.to_string_lossy()).unwrap();
    let agent_id = format!(
        "{}:project:{}",
        icydog_core::adapters::CLIENT_ALL,
        icydog_core::store::path_string(&project.canonicalize().unwrap())
    );
    ops::create_config(&env, "cfg", "demo").unwrap();

    let unmanaged = project.join(".claude").join("skills").join("demo");
    fs::create_dir_all(&unmanaged).unwrap();
    fs::write(unmanaged.join("keep.txt"), "mine").unwrap();

    ops::bind_agent_config(&env, &agent_id, "cfg").unwrap();
    assert!(unmanaged.join("keep.txt").exists());
    let graph = ops::get_graph(&env).unwrap();
    let agent = graph
        .agents
        .iter()
        .find(|a| a.id == format!("agent:{agent_id}"))
        .unwrap();
    assert_eq!(agent.status, "conflict");
    let report = ops::apply_all(&env).unwrap();
    assert!(!report.errors.is_empty());
}

#[test]
fn reimport_updates_package_in_place() {
    let (tmp, env) = make_env();
    let skill_src = tmp.path().join("src-skill");
    write_skill(&skill_src, "demo");
    let project = tmp.path().join("project");
    fs::create_dir_all(&project).unwrap();
    mark_project_used(&env, &project, &["claude-code", "kimi-code"]);
    ops::import_package(
        &env,
        &skill_src.to_string_lossy(),
        Some("demo".to_string()),
        None,
    )
    .unwrap();
    let first_digest = ops::get_graph(&env).unwrap().packages[0].digest.clone();

    ops::create_config(&env, "cfg", "demo").unwrap();
    ops::add_project_agent(&env, &project.to_string_lossy()).unwrap();
    let agent_id = format!(
        "{}:project:{}",
        icydog_core::adapters::CLIENT_ALL,
        icydog_core::store::path_string(&project.canonicalize().unwrap())
    );
    ops::bind_agent_config(&env, &agent_id, "cfg").unwrap();

    fs::write(skill_src.join("SKILL.md"), "updated content\n").unwrap();
    ops::import_package(
        &env,
        &skill_src.to_string_lossy(),
        Some("demo".to_string()),
        None,
    )
    .unwrap();
    let graph = ops::get_graph(&env).unwrap();
    assert_ne!(graph.packages[0].digest, first_digest);
    let link = project.join(".claude").join("skills").join("demo");
    assert!(fs::read_to_string(link.join("SKILL.md"))
        .unwrap()
        .contains("updated content"));
}

#[test]
fn only_independent_sources_are_updatable() {
    let (tmp, env) = make_env();
    fs::create_dir_all(env.real_home.join(".claude")).unwrap();
    let native = env.home.join(".claude.json");
    fs::write(&native, r#"{"mcpServers":{"adopted":{"command":"mine"}}}"#).unwrap();
    write_skill(&env.home.join(".claude/skills/design"), "design");
    ops::ensure_self_mcp_package(&env, &tmp.path().join("my app.exe")).unwrap();
    ops::refresh_agents_with(&env, &offline).unwrap();
    let dir = tmp.path().join("external");
    write_skill(&dir, "external");
    ops::import_package(&env, &dir.to_string_lossy(), Some("external".into()), None).unwrap();
    let graph = ops::get_graph(&env).unwrap();
    assert!(
        graph
            .packages
            .iter()
            .any(|p| p.name == "external" && p.can_update)
    );
    for name in ["icydog", "adopted", "design"] {
        assert!(
            graph
                .packages
                .iter()
                .any(|p| p.name == name && !p.can_update)
        );
        let err = ops::check_package_update(&env, name).unwrap_err();
        assert!(err.to_string().contains("no independent update source"));
    }
}

#[test]
fn diagnose_is_read_only_and_repair_reports_the_remaining_state() {
    let (tmp, env) = make_env();
    fs::create_dir_all(env.real_home.join(".claude")).unwrap();
    let native = env.home.join(".claude.json");
    ops::ensure_self_mcp_package(&env, &tmp.path().join("icydog-desktop.exe")).unwrap();
    fs::write(&native, r#"{"user":true}"#).unwrap();
    let diagnosis = ops::doctor(&env, false).unwrap();
    assert!(!diagnosis.diagnostics.is_empty());
    assert!(diagnosis.changed.is_empty());
    assert_eq!(fs::read_to_string(&native).unwrap(), r#"{"user":true}"#);
    let fixed = ops::doctor(&env, true).unwrap();
    assert!(!fixed.changed.is_empty());
    assert!(fixed.diagnostics.is_empty());
    assert!(fixed.errors.is_empty());
    let doc: serde_json::Value = serde_json::from_slice(&fs::read(&native).unwrap()).unwrap();
    assert_eq!(doc["user"], true);
    assert!(doc["mcpServers"]["icydog"].is_object());
}

#[test]
fn check_package_update_installs_new_content_or_reports_latest() {
    let (tmp, env) = make_env();
    let skill_src = tmp.path().join("src-skill");
    write_skill(&skill_src, "demo");
    ops::import_package(
        &env,
        &skill_src.to_string_lossy(),
        Some("demo".to_string()),
        None,
    )
    .unwrap();
    ops::create_config(&env, "cfg", "demo").unwrap();
    let project = tmp.path().join("project");
    fs::create_dir_all(&project).unwrap();
    mark_project_used(&env, &project, &["claude-code", "kimi-code"]);
    ops::add_project_agent(&env, &project.to_string_lossy()).unwrap();
    let agent_id = format!(
        "{}:project:{}",
        icydog_core::adapters::CLIENT_ALL,
        icydog_core::store::path_string(&project.canonicalize().unwrap())
    );
    ops::bind_agent_config(&env, &agent_id, "cfg").unwrap();

    let first = ops::check_package_update(&env, "demo").unwrap();
    assert!(!first.updated);

    fs::write(skill_src.join("SKILL.md"), "newer content\n").unwrap();
    let second = ops::check_package_update(&env, "demo").unwrap();
    assert!(second.updated);
    let link = project.join(".claude").join("skills").join("demo");
    assert!(fs::read_to_string(link.join("SKILL.md"))
        .unwrap()
        .contains("newer content"));

    let third = ops::check_package_update(&env, "demo").unwrap();
    assert!(!third.updated);
}

#[test]
fn delete_agent_cleans_artifacts_and_hides_global_agent() {
    let (tmp, env) = make_env();
    fs::create_dir_all(env.real_home.join(".kimi-code")).unwrap();
    let skill_src = tmp.path().join("src-skill");
    write_skill(&skill_src, "demo");
    ops::import_package(
        &env,
        &skill_src.to_string_lossy(),
        Some("demo".to_string()),
        None,
    )
    .unwrap();
    ops::create_config(&env, "cfg", "demo").unwrap();
    ops::bind_agent_config(&env, "kimi-code:global", "cfg").unwrap();

    let link = env.home.join(".kimi-code").join("skills").join("demo");
    assert!(link.exists());
    assert!(ops::get_graph(&env)
        .unwrap()
        .agents
        .iter()
        .any(|a| a.id == "agent:kimi-code:global"));

    ops::delete_agent(&env, "kimi-code:global").unwrap();
    assert!(!link.exists());
    let graph = ops::get_graph(&env).unwrap();
    assert!(!graph.agents.iter().any(|a| a.id == "agent:kimi-code:global"));

    assert!(ops::delete_package(&env, "demo").is_err());
    ops::delete_config(&env, "cfg").unwrap();
    ops::delete_package(&env, "demo").unwrap();
    let graph = ops::get_graph(&env).unwrap();
    assert!(graph.packages.is_empty());
    assert!(!env.paths.store_dir().join("demo").exists());
}

#[test]
fn refresh_agents_restores_deleted_global_agents() {
    let (_tmp, env) = make_env();
    fs::create_dir_all(env.real_home.join(".claude")).unwrap();
    fs::create_dir_all(env.real_home.join(".kimi-code")).unwrap();

    let graph = ops::get_graph(&env).unwrap();
    assert!(graph.agents.iter().any(|a| a.id == "agent:claude-code:global"));
    assert!(graph.agents.iter().any(|a| a.id == "agent:kimi-code:global"));

    ops::delete_agent(&env, "claude-code:global").unwrap();
    let graph = ops::get_graph(&env).unwrap();
    assert!(!graph.agents.iter().any(|a| a.id == "agent:claude-code:global"));

    let graph = ops::refresh_agents_with(&env, &offline).unwrap();
    assert!(graph.agents.iter().any(|a| a.id == "agent:claude-code:global"));
    assert!(graph.agents.iter().any(|a| a.id == "agent:kimi-code:global"));
}

#[test]
fn refresh_agents_adopts_existing_skills_and_mcps() {
    let (_tmp, env) = make_env();
    fs::create_dir_all(env.real_home.join(".claude")).unwrap();
    let skill = env.home.join(".claude").join("skills").join("my-skill");
    write_skill(&skill, "my-skill");
    fs::write(skill.join("notes.txt"), "keep me").unwrap();
    let claude_json = env.home.join(".claude.json");
    fs::write(
        &claude_json,
        r#"{"otherKey":true,"mcpServers":{"tavily":{"command":"npx","args":["-y","tavily-mcp"],"env":{"TAVILY_API_KEY":"x"}}}}"#,
    )
    .unwrap();

    let graph = ops::refresh_agents_with(&env, &offline).unwrap();
    assert!(graph
        .packages
        .iter()
        .any(|p| p.name == "my-skill" && p.kind == icydog_core::model::PackageKind::Skill));
    assert!(graph
        .packages
        .iter()
        .any(|p| p.name == "tavily" && p.kind == icydog_core::model::PackageKind::Mcp));
    let agent = graph
        .agents
        .iter()
        .find(|a| a.id == "agent:claude-code:global")
        .unwrap();
    assert_eq!(agent.configs.len(), 2);
    assert_eq!(agent.status, "ok");

    // The skill directory moved into the store and is linked back in place.
    assert!(env
        .paths
        .store_dir()
        .join("my-skill")
        .join("notes.txt")
        .is_file());
    assert!(skill.join("notes.txt").is_file());
    // The MCP entry now lives under its icydog- key; user data stays.
    let doc: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&claude_json).unwrap()).unwrap();
    assert!(doc["mcpServers"].get("tavily").is_none());
    assert_eq!(doc["mcpServers"]["icydog-tavily"]["command"], "npx");
    assert_eq!(doc["mcpServers"]["icydog-tavily"]["env"]["TAVILY_API_KEY"], "x");
    assert_eq!(doc["otherKey"], true);

    // A second refresh adopts nothing new.
    let again = ops::refresh_agents_with(&env, &offline).unwrap();
    assert_eq!(again.packages.len(), graph.packages.len());
    assert_eq!(again.configs.len(), graph.configs.len());
}

#[test]
fn refresh_survives_broken_client_and_keeps_adopted_skills() {
    let (_tmp, env) = make_env();
    fs::create_dir_all(env.real_home.join(".claude")).unwrap();
    fs::create_dir_all(env.real_home.join(".codex")).unwrap();
    let skill = env.home.join(".claude").join("skills").join("my-skill");
    write_skill(&skill, "my-skill");
    fs::create_dir_all(env.home.join(".codex")).unwrap();
    fs::write(env.home.join(".codex/config.toml"), "not = [valid").unwrap();

    // Codex 的配置损坏不应让整个刷新失败，更不应丢掉已从 Claude 目录接管进 store 的 skill。
    let graph = ops::refresh_agents_with(&env, &offline).unwrap();
    assert!(graph
        .packages
        .iter()
        .any(|p| p.name == "my-skill"));
    assert!(env
        .paths
        .store_dir()
        .join("my-skill")
        .join("SKILL.md")
        .is_file());
    assert!(skill.join("SKILL.md").is_file());
    let state = ops::get_state(&env).unwrap();
    assert!(state.packages.contains_key("my-skill"));
    assert!(state
        .agents
        .get("claude-code:global")
        .is_some_and(|agent| !agent.configs.is_empty()));
    // Codex 自身配置解析失败应体现在 apply 错误里，而不是阻断刷新。
    assert!(graph
        .apply_errors
        .iter()
        .any(|error| error.contains("codex:global")));
}

#[test]
fn unsupported_client_agents_are_pruned_from_state() {
    let (_tmp, env) = make_env();
    fs::create_dir_all(env.paths.root.join("store")).unwrap();
    fs::write(
        env.paths.state_file(),
        "schema_version = 3\n\n[agents.\"copilot:project:/tmp/demo\"]\nclient = \"copilot\"\nscope = \"project\"\ntarget = \"/tmp/demo\"\nconfigs = []\n",
    )
    .unwrap();
    let state = ops::get_state(&env).unwrap();
    assert!(!state.agents.contains_key("copilot:project:/tmp/demo"));
}

#[test]
fn delete_agent_removes_self_mcp_entry_and_keeps_user_config() {
    let (_tmp, mut env) = make_env();
    env.sandbox = Some(env.home.clone());
    fs::create_dir_all(env.real_home.join(".claude")).unwrap();
    let claude_json = env.home.join(".claude.json");
    fs::write(
        &claude_json,
        r#"{"otherKey":true,"mcpServers":{"mine":{"command":"echo","args":["hi"]}}}"#,
    )
    .unwrap();
    let command = std::path::Path::new("C:/Program Files/icydog/icydog-desktop.exe");
    let statuses = ops::register_self_mcp(&env, command);
    assert!(statuses.iter().all(|item| item.state == "ok"));

    ops::delete_agent(&env, "claude-code:global").unwrap();
    let doc: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&claude_json).unwrap()).unwrap();
    assert_eq!(doc["otherKey"], true);
    let servers = doc["mcpServers"].as_object().unwrap();
    assert!(servers.contains_key("mine"));
    assert!(!servers.contains_key("icydog"));

    // 删除全局 Agent 会记入 ignored_agents，之后不会再被自动探测回来。
    let state = ops::get_state(&env).unwrap();
    assert!(!state.agents.contains_key("claude-code:global"));
    assert!(state.ignored_agents.contains("claude-code:global"));
}

#[test]
fn restore_all_converts_links_back_to_dirs_and_removes_managed_mcp() {
    let (tmp, mut env) = make_env();
    env.sandbox = Some(env.home.clone());
    fs::create_dir_all(env.real_home.join(".claude")).unwrap();
    fs::create_dir_all(env.real_home.join(".kimi-code")).unwrap();
    let claude_json = env.home.join(".claude.json");
    fs::write(
        &claude_json,
        r#"{"otherKey":true,"mcpServers":{"mine":{"command":"echo","args":["hi"]}}}"#,
    )
    .unwrap();

    let skill_src = tmp.path().join("src-skill");
    write_skill(&skill_src, "demo");
    ops::import_package(
        &env,
        &skill_src.to_string_lossy(),
        Some("demo".to_string()),
        None,
    )
    .unwrap();
    let mcp_src = tmp.path().join("src-mcp");
    write_mcp(&mcp_src, "demo-mcp");
    ops::import_package(
        &env,
        &mcp_src.to_string_lossy(),
        Some("demo-mcp".to_string()),
        None,
    )
    .unwrap();

    let project = tmp.path().join("project");
    fs::create_dir_all(project.join(".git/info")).unwrap();
    fs::write(project.join(".git/info/exclude"), "# keep\n").unwrap();
    mark_project_used(&env, &project, &["claude-code", "kimi-code"]);
    ops::add_project_agent(&env, &project.to_string_lossy()).unwrap();
    let project_id = format!(
        "{}:project:{}",
        icydog_core::adapters::CLIENT_ALL,
        icydog_core::store::path_string(&project.canonicalize().unwrap())
    );
    ops::create_config(&env, "skill-cfg", "demo").unwrap();
    ops::bind_agent_config(&env, "claude-code:global", "skill-cfg").unwrap();
    ops::bind_agent_config(&env, "claude-code:global", "demo-mcp").unwrap();
    ops::bind_agent_config(&env, &project_id, "skill-cfg").unwrap();
    let command = std::path::Path::new("C:/Program Files/icydog/icydog-desktop.exe");
    ops::register_self_mcp(&env, command);

    let claude_link = env.home.join(".claude/skills/demo");
    let project_link = project.join(".claude/skills/demo");
    let kimi_project_link = project.join(".kimi-code/skills/demo");
    for link in [&claude_link, &project_link, &kimi_project_link] {
        assert!(
            fs::symlink_metadata(link).unwrap().file_type().is_symlink(),
            "{} should be a managed link",
            link.display()
        );
    }
    let exclude = project.join(".git/info/exclude");
    let exclude_text = fs::read_to_string(&exclude).unwrap();
    assert!(exclude_text.contains("/.claude/skills/demo"));
    assert!(exclude_text.contains("/.kimi-code/skills/demo"));
    let doc: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&claude_json).unwrap()).unwrap();
    assert!(doc["mcpServers"].get("icydog").is_some());
    assert!(doc["mcpServers"].get("icydog-demo-mcp").is_some());

    let report = ops::restore_all(&env).unwrap();
    assert!(report.errors.is_empty(), "{:?}", report.errors);
    assert!(!report.changed.is_empty());

    // 托管链接变回含完整内容的实体目录。
    for dir in [&claude_link, &project_link, &kimi_project_link] {
        assert!(
            !fs::symlink_metadata(dir).unwrap().file_type().is_symlink(),
            "{} should be a real directory",
            dir.display()
        );
        assert!(dir.join("SKILL.md").is_file());
    }

    // 只移除 icydog 托管的 MCP 条目，用户条目和其余字段保留。
    let doc: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&claude_json).unwrap()).unwrap();
    assert_eq!(doc["otherKey"], true);
    let servers = doc["mcpServers"].as_object().unwrap();
    assert!(servers.contains_key("mine"));
    assert!(!servers.contains_key("icydog"));
    assert!(!servers.contains_key("icydog-demo-mcp"));

    // 项目 exclude 中的托管路径被移除，其它行保留。
    let exclude_text = fs::read_to_string(&exclude).unwrap();
    assert!(exclude_text.contains("# keep"));
    assert!(!exclude_text.contains("/.claude/skills/demo"));
    assert!(!exclude_text.contains("/.kimi-code/skills/demo"));

    // 绑定清空，包与配置仍保留在 state 中。
    let state = ops::get_state(&env).unwrap();
    assert!(state.agents.values().all(|agent| agent.configs.is_empty()));
    assert!(state.packages.contains_key("demo"));
    assert!(state.packages.contains_key("demo-mcp"));
    assert!(state.configs.contains_key("skill-cfg"));

    // 幂等：再次还原没有可改动的项。
    let again = ops::restore_all(&env).unwrap();
    assert!(again.errors.is_empty(), "{:?}", again.errors);
    assert!(again.changed.is_empty(), "{:?}", again.changed);
}

#[test]
fn refresh_agents_groups_scattered_skills_by_prefix() {
    let (_tmp, env) = make_env();
    fs::create_dir_all(env.real_home.join(".claude")).unwrap();
    let skills = env.home.join(".claude").join("skills");
    write_skill(&skills.join("apifox-branch"), "apifox-branch");
    write_skill(&skills.join("apifox-cli"), "apifox-cli");
    write_skill(&skills.join("web-design-guidelines"), "web-design-guidelines");

    let graph = ops::refresh_agents_with(&env, &offline).unwrap();
    let apifox = graph.packages.iter().find(|p| p.name == "apifox").unwrap();
    assert_eq!(
        apifox.skill_names,
        vec!["apifox-branch".to_string(), "apifox-cli".to_string()]
    );
    assert!(graph
        .packages
        .iter()
        .any(|p| p.name == "web-design-guidelines"));
    assert!(!graph.packages.iter().any(|p| p.name == "apifox-branch"));

    let agent = graph
        .agents
        .iter()
        .find(|a| a.id == "agent:claude-code:global")
        .unwrap();
    assert_eq!(agent.status, "ok");
    assert!(skills.join("apifox-branch").join("SKILL.md").is_file());
    assert!(env
        .paths
        .store_dir()
        .join("apifox")
        .join("apifox-cli")
        .join("SKILL.md")
        .is_file());
    assert!(env
        .paths
        .store_dir()
        .join("web-design-guidelines")
        .join("SKILL.md")
        .is_file());
}

#[test]
fn refresh_agents_classifies_skills_and_mcps_via_repo_lookup() {
    let (_tmp, env) = make_env();
    fs::create_dir_all(env.real_home.join(".claude")).unwrap();
    let skills = env.home.join(".claude").join("skills");
    write_skill(&skills.join("banner-design"), "banner-design");
    write_skill(&skills.join("brand"), "brand");
    write_skill(&skills.join("ui-ux-pro-max"), "ui-ux-pro-max");
    let claude_json = env.home.join(".claude.json");
    fs::write(
        &claude_json,
        r#"{"mcpServers":{"demo":{"command":"npx","args":["-y","@acme/demo-mcp@1.0.0"]}}}"#,
    )
    .unwrap();

    let fetch = |url: &str| -> Result<String> {
        if url.contains("/search/repositories?q=ui-ux-pro-max") {
            return Ok(serde_json::json!({
                "items": [{ "full_name": "acme/ui-ux-pro-max-skill", "default_branch": "main" }]
            })
            .to_string());
        }
        if url.contains("/search/repositories") {
            return Ok(serde_json::json!({ "items": [] }).to_string());
        }
        if url.contains("/repos/acme/ui-ux-pro-max-skill/git/trees/main") {
            return Ok(serde_json::json!({
                "tree": [
                    { "path": ".claude/skills/banner-design/SKILL.md" },
                    { "path": ".claude/skills/brand/SKILL.md" },
                    { "path": ".claude/skills/ui-ux-pro-max/SKILL.md" },
                    { "path": "cli/assets/skills/brand/SKILL.md" }
                ]
            })
            .to_string());
        }
        if url == "https://registry.npmjs.org/%40acme%2Fdemo-mcp" {
            return Ok(serde_json::json!({
                "repository": { "url": "git+https://github.com/acme/demo-mcp.git" }
            })
            .to_string());
        }
        Err(CoreError::msg("unexpected url"))
    };

    let graph = ops::refresh_agents_with(&env, &fetch).unwrap();
    let bundle = graph
        .packages
        .iter()
        .find(|p| p.name == "ui-ux-pro-max-skill")
        .expect("scattered skills grouped by source repo");
    assert_eq!(bundle.source_label, "github: acme/ui-ux-pro-max-skill/.claude/skills");
    assert_eq!(bundle.skill_names.len(), 3);
    assert!(!graph.packages.iter().any(|p| p.name == "brand"));
    let mcp = graph
        .packages
        .iter()
        .find(|p| p.name == "demo" && p.kind == icydog_core::model::PackageKind::Mcp)
        .unwrap();
    assert_eq!(mcp.source_label, "github: acme/demo-mcp");

    let agent = graph
        .agents
        .iter()
        .find(|a| a.id == "agent:claude-code:global")
        .unwrap();
    assert_eq!(agent.status, "ok");
    assert_eq!(agent.configs.len(), 2);
    assert!(env
        .paths
        .store_dir()
        .join("ui-ux-pro-max-skill")
        .join("brand")
        .join("SKILL.md")
        .is_file());
    assert!(skills.join("brand").join("SKILL.md").is_file());
}

#[test]
fn register_self_mcp_creates_package_config_and_bindings_idempotently() {
    let (_tmp, env) = make_env();
    fs::create_dir_all(env.real_home.join(".claude")).unwrap();
    fs::create_dir_all(env.real_home.join(".kimi-code")).unwrap();
    fs::create_dir_all(env.home.join(".kimi-code")).unwrap();
    let claude_json = env.home.join(".claude.json");
    fs::write(
        &claude_json,
        r#"{"otherKey":true,"mcpServers":{"tavily":{"command":"npx","args":["tavily-mcp"]}}}"#,
    )
    .unwrap();
    let command = std::path::Path::new("C:/Program Files/icydog/icydog-desktop.exe");

    let statuses = ops::register_self_mcp(&env, command);
    assert_eq!(statuses.len(), 2);
    assert!(statuses.iter().all(|item| item.state == "ok"));

    let graph = ops::get_graph(&env).unwrap();
    let pkg = graph
        .packages
        .iter()
        .find(|p| p.name == "icydog")
        .expect("self package created in store");
    assert_eq!(pkg.kind, icydog_core::model::PackageKind::Mcp);
    assert_eq!(graph.configs.len(), 1);
    assert_eq!(graph.configs[0].name, "icydog");
    assert_eq!(graph.configs[0].package, "icydog");
    for id in ["agent:claude-code:global", "agent:kimi-code:global"] {
        let agent = graph.agents.iter().find(|a| a.id == id).unwrap();
        assert_eq!(agent.configs, vec!["icydog"]);
        assert_eq!(agent.status, "ok");
    }
    let manifest =
        icydog_core::store::mcp_manifest(&env.paths.store_dir().join("icydog")).unwrap();
    assert_eq!(
        manifest["command"],
        "C:/Program Files/icydog/icydog-desktop.exe"
    );
    assert_eq!(manifest["args"][0], "mcp");

    let doc: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&claude_json).unwrap()).unwrap();
    assert_eq!(
        doc["mcpServers"]["icydog"]["command"],
        "C:/Program Files/icydog/icydog-desktop.exe"
    );
    assert_eq!(doc["mcpServers"]["icydog"]["args"][0], "mcp");
    assert_eq!(doc["mcpServers"]["tavily"]["command"], "npx");
    assert_eq!(doc["otherKey"], true);
    let kimi_json = env.home.join(".kimi-code").join("mcp.json");
    let kimi_doc: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&kimi_json).unwrap()).unwrap();
    assert_eq!(kimi_doc["mcpServers"]["icydog"]["args"][0], "mcp");

    let before = fs::read_to_string(&claude_json).unwrap();
    let again = ops::register_self_mcp(&env, command);
    assert!(again.iter().all(|item| item.state == "ok"));
    assert_eq!(fs::read_to_string(&claude_json).unwrap(), before);
    let graph = ops::get_graph(&env).unwrap();
    assert_eq!(graph.configs.len(), 1);
    assert_eq!(graph.packages.iter().filter(|p| p.name == "icydog").count(), 1);
    let claude = graph
        .agents
        .iter()
        .find(|a| a.id == "agent:claude-code:global")
        .unwrap();
    assert_eq!(claude.configs, vec!["icydog"]);

    // A new executable path updates the managed entry in bound agents.
    let other = std::path::Path::new("D:/other/icydog-desktop.exe");
    let statuses = ops::register_self_mcp(&env, other);
    assert!(statuses.iter().all(|item| item.state == "ok"));
    let doc: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&claude_json).unwrap()).unwrap();
    assert_eq!(
        doc["mcpServers"]["icydog"]["command"],
        "D:/other/icydog-desktop.exe"
    );
}

#[test]
fn register_self_mcp_leaves_conflicting_entry_unmanaged() {
    let (_tmp, env) = make_env();
    fs::create_dir_all(env.real_home.join(".claude")).unwrap();
    fs::create_dir_all(env.real_home.join(".kimi-code")).unwrap();
    fs::create_dir_all(env.home.join(".kimi-code")).unwrap();
    let claude_json = env.home.join(".claude.json");
    let raw = r#"{"mcpServers":{"icydog":{"command":"C:/custom/icydog.exe","args":["mcp"]}}}"#;
    fs::write(&claude_json, raw).unwrap();
    let command = std::path::Path::new("C:/Program Files/icydog/icydog-desktop.exe");

    let statuses = ops::register_self_mcp(&env, command);
    let claude = statuses
        .iter()
        .find(|item| item.client == "claude-code")
        .unwrap();
    assert_eq!(claude.state, "conflict");
    assert_eq!(
        claude.message.as_deref(),
        Some("command: C:/custom/icydog.exe")
    );
    assert_eq!(fs::read_to_string(&claude_json).unwrap(), raw);
    let kimi = statuses
        .iter()
        .find(|item| item.client == "kimi-code")
        .unwrap();
    assert_eq!(kimi.state, "ok");

    let graph = ops::get_graph(&env).unwrap();
    let claude_agent = graph
        .agents
        .iter()
        .find(|a| a.id == "agent:claude-code:global")
        .unwrap();
    assert!(claude_agent.configs.is_empty());
    let kimi_agent = graph
        .agents
        .iter()
        .find(|a| a.id == "agent:kimi-code:global")
        .unwrap();
    assert_eq!(kimi_agent.configs, vec!["icydog"]);
}

#[test]
fn codex_self_mcp_respects_pause_until_explicit_registration() {
    let (_tmp, env) = make_env();
    fs::create_dir_all(env.real_home.join(".codex")).unwrap();
    fs::create_dir_all(env.home.join(".codex")).unwrap();
    let file = env.home.join(".codex/config.toml");
    let exe = env.home.join("app space/icydog-desktop.exe");
    fs::write(&file, "# custom\n[mcp_servers.other]\ncommand = 'other'\n").unwrap();
    let installed = || {
        let parsed: toml::Value = toml::from_str(&fs::read_to_string(&file).unwrap()).unwrap();
        assert_eq!(
            parsed["mcp_servers"]["other"]["command"].as_str(),
            Some("other")
        );
        parsed["mcp_servers"].get("icydog").is_some()
    };
    ops::maintain_self_mcp(&env, &exe);
    assert!(!installed());
    ops::bind_self_mcp(&env, &exe, "codex").unwrap();
    assert!(installed());
    for enabled in [false, true, false] {
        let snapshot = ops::set_config_enabled(&env, "icydog", enabled).unwrap();
        assert!(snapshot.apply_errors.is_empty());
        assert_eq!(installed(), enabled);
        assert_eq!(snapshot.configs[0].enabled, enabled);
        assert_eq!(snapshot.configs[0].agent_count, 1);
    }
    ops::maintain_self_mcp(&env, &exe);
    assert!(!installed());
    assert_eq!(ops::self_mcp_status(&env, &exe)[0].state, "missing");
    assert_eq!(ops::register_self_mcp(&env, &exe)[0].state, "ok");
    assert!(installed());
    assert!(ops::get_graph(&env).unwrap().configs[0].enabled);
    // A protected user edit is kept and must not be reported as removed.
    let custom = "[mcp_servers.icydog]\ncommand = 'custom'\n";
    fs::write(&file, custom).unwrap();
    let paused = ops::set_config_enabled(&env, "icydog", false).unwrap();
    assert!(
        paused
            .apply_errors
            .iter()
            .any(|e| e.contains("codex:global"))
    );
    assert_eq!(fs::read_to_string(file).unwrap(), custom);
}

#[test]
fn codex_adopts_both_skill_roots_in_place_and_restores_originals() {
    let (_tmp, env) = make_env();
    fs::create_dir_all(env.real_home.join(".codex")).unwrap();
    let shared = env.home.join(".agents/skills");
    let native = env.home.join(".codex/skills");
    write_skill(&shared.join("orca-cli"), "orca-cli");
    write_skill(&shared.join("zhipu-imagegen"), "zhipu-imagegen");
    write_skill(&native.join("native"), "native");
    write_skill(&native.join(".system"), "system");
    for dir in [&native, &shared] {
        write_skill(&dir.join("duplicate"), "duplicate");
    }
    let original = fs::read(shared.join("orca-cli/SKILL.md")).unwrap();
    for _ in 0..2 {
        let graph = ops::refresh_agents_with(&env, &offline).unwrap();
        assert!(graph.apply_errors.is_empty(), "{:?}", graph.apply_errors);
        assert_eq!(graph.packages.len(), 3);
        assert_eq!(graph.agents[0].status, "ok");
        for name in ["orca-cli", "zhipu-imagegen"] {
            assert!(shared.join(name).is_symlink());
            assert!(!native.join(name).exists());
        }
        assert!(native.join("native").is_symlink());
        assert!(!shared.join("native").exists());
        assert!(!native.join(".system").is_symlink());
        for dir in [&native, &shared] {
            assert!(!dir.join("duplicate").is_symlink());
        }
    }
    ops::set_config_enabled(&env, "orca-cli-default", false).unwrap();
    assert!(!shared.join("orca-cli").exists());
    ops::set_config_enabled(&env, "orca-cli-default", true).unwrap();
    assert!(shared.join("orca-cli").is_symlink());
    ops::unbind_agent_config(&env, "codex:global", "zhipu-imagegen-default").unwrap();
    assert!(!shared.join("zhipu-imagegen").exists());
    ops::prepare_uninstall(&env).unwrap();
    assert_eq!(fs::read(shared.join("orca-cli/SKILL.md")).unwrap(), original);
    assert!(shared.join("zhipu-imagegen/SKILL.md").is_file());
    assert!(!shared.join("orca-cli").is_symlink());
    assert!(!native.join("native").is_symlink());
    assert!(!native.join("orca-cli").exists());
}

#[test]
fn codex_shared_skills_respect_sandbox_and_restore_all() {
    let (_tmp, env) = make_env();
    fs::create_dir_all(env.real_home.join(".codex")).unwrap();
    let outside = env.real_home.join(".agents/skills/other");
    let inside = env.home.join(".agents/skills/mine");
    write_skill(&outside, "other");
    write_skill(&inside, "mine");
    let graph = ops::refresh_agents_with(&env, &offline).unwrap();
    assert_eq!(graph.packages.len(), 1);
    assert!(inside.is_symlink());
    assert!(!outside.is_symlink());
    ops::restore_all(&env).unwrap();
    assert!(inside.join("SKILL.md").is_file());
    assert!(!inside.is_symlink());
}

#[test]
fn organizing_requires_the_calling_agents_live_global_binding() {
    let (_tmp, env) = make_env();
    fs::create_dir_all(env.real_home.join(".codex")).unwrap();
    fs::create_dir_all(env.real_home.join(".claude")).unwrap();
    let exe = std::env::current_exe().unwrap();
    let file = env.home.join(".codex/config.toml");
    let claude = env.home.join(".claude.json");
    let invoke = |client| {
        let msg = br#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"refresh","arguments":{"agent":"codex"}}}"#;
        let mut out = Vec::new();
        icydog_core::mcp::serve_io(&env, client, &msg[..], &mut out).unwrap();
        let reply: serde_json::Value = serde_json::from_slice(&out).unwrap();
        !reply["result"]["isError"].as_bool().unwrap()
    };
    ops::maintain_self_mcp(&env, &exe);
    assert!(!file.exists() && !claude.exists());
    assert!(ops::get_graph(&env).unwrap().packages.is_empty());
    assert!(!invoke(Some("codex")));
    assert!(ops::bind_self_mcp(&env, &exe, "missing").is_err());
    ops::bind_self_mcp(&env, &exe, "codex").unwrap();
    assert!(!claude.exists());
    assert!(!invoke(None));
    assert!(!invoke(Some("claude-code")));
    assert!(invoke(Some("codex")));
    let saved = fs::read(&file).unwrap();
    fs::write(&file, "# removed by client\n").unwrap();
    ops::maintain_self_mcp(&env, &exe);
    assert!(!invoke(Some("codex")));
    assert_eq!(fs::read_to_string(&file).unwrap(), "# removed by client\n");
    fs::write(&file, saved).unwrap();
    ops::set_config_enabled(&env, "icydog", false).unwrap();
    assert!(!invoke(Some("codex")));
    ops::set_config_enabled(&env, "icydog", true).unwrap();
    ops::bind_self_mcp(&env, &exe, "claude-code").unwrap();
    ops::unbind_agent_config(&env, "codex:global", "icydog").unwrap();
    ops::maintain_self_mcp(&env, &exe);
    assert!(!invoke(Some("codex")));
    assert!(invoke(Some("claude-code")));
    ops::prepare_uninstall(&env).unwrap();
    assert!(!invoke(Some("claude-code")));
}

#[test]
fn discovery_helper_refuses_unsandboxed_targets() {
    let (_tmp, mut env) = make_env();
    env.sandbox = None;
    assert!(ops::refresh_agents_with(&env, &offline).is_err());
    assert!(!env.paths.state_file().exists());
}

#[test]
fn upgrade_scopes_only_existing_owned_global_registrations() {
    let (_tmp, env) = make_env();
    fs::create_dir_all(env.real_home.join(".claude")).unwrap();
    let exe = std::env::current_exe().unwrap();
    ops::bind_self_mcp(&env, &exe, "claude-code").unwrap();
    let file = env.home.join(".claude.json");
    let mut doc: serde_json::Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    doc["mcpServers"]["icydog"]["args"] = serde_json::json!(["mcp"]);
    fs::write(&file, doc.to_string()).unwrap();
    fs::create_dir_all(env.real_home.join(".codex")).unwrap();
    ops::maintain_self_mcp(&env, &exe);
    assert!(!env.home.join(".codex/config.toml").exists());
    assert!(fs::read_to_string(&file).unwrap().contains("--agent"));
    doc["mcpServers"]["icydog"]["args"] = serde_json::json!(["mcp", "custom"]);
    fs::write(&file, doc.to_string()).unwrap();
    ops::maintain_self_mcp(&env, &exe);
    assert!(ops::bind_self_mcp(&env, &exe, "claude-code").is_err());
    assert_eq!(fs::read_to_string(&file).unwrap(), doc.to_string());
}

#[test]
fn refresh_preserves_codex_bundled_node_repl_but_adopts_custom_namesakes() {
    for (exe, protected) in [
        (
            r"C:\Program Files\WindowsApps\OpenAI.Codex_12\app\resources\cua_node\bin\node_repl.exe",
            true,
        ),
        (
            "/Applications/Codex.app/Contents/Resources/cua_node/bin/node_repl",
            true,
        ),
        ("/opt/user/bin/node_repl", false),
    ] {
        let (_tmp, env) = make_env();
        fs::create_dir_all(env.real_home.join(".codex")).unwrap();
        fs::create_dir_all(env.home.join(".codex")).unwrap();
        let file = env.home.join(".codex/config.toml");
        let original = format!("# user\n[mcp_servers.node_repl]\ncommand = '{exe}'\nargs = []\n");
        fs::write(&file, &original).unwrap();
        for _ in 0..2 {
            let graph = ops::refresh_agents_with(&env, &offline).unwrap();
            assert_eq!(
                graph.packages.iter().any(|p| p.name == "node_repl"),
                !protected
            );
            let text = fs::read_to_string(&file).unwrap();
            if protected {
                assert_eq!(text, original);
                assert!(!env.paths.store_dir().join("node_repl").exists());
            } else {
                assert!(text.contains("[mcp_servers.icydog-node_repl]"));
            }
        }
    }
}

// Recreate the previous release's auto-adoption using a synthetic command,
// then substitute a bundled path in all three records under the test lock.
fn previous_codex_repl(env: &AdapterEnv) -> std::path::PathBuf {
    use icydog_core::{state, store};
    fs::create_dir_all(env.real_home.join(".codex")).unwrap();
    fs::create_dir_all(env.home.join(".codex")).unwrap();
    let file = env.home.join(".codex/config.toml");
    fs::write(&file, "# keep\nmodel = 'custom'\n[mcp_servers.node_repl]\ncommand = 'sample'\nargs = []\n[mcp_servers.node_repl.env]\nEXAMPLE = 'keep'\n").unwrap();
    ops::refresh_agents_with(env, &offline).unwrap();
    let path = "/Applications/Codex.app/Contents/Resources/cua_node/bin/node_repl";
    state::with_state_lock(&env.paths, |state| {
        let dir = env.paths.store_dir().join("node_repl");
        for f in [&file, &dir.join("mcp.toml")] {
            fs::write(f, fs::read_to_string(f)?.replace("sample", path))?;
        }
        state.packages.get_mut("node_repl").unwrap().digest = store::digest_dir(&dir)?;
        let originals = state.adopted_mcps.get_mut("codex").unwrap();
        let saved = originals.get_mut("node_repl").unwrap();
        *saved = saved.replace("sample", path);
        state::save_state_to(&env.paths, state)
    })
    .unwrap();
    file
}

#[test]
fn refresh_releases_only_proven_codex_repl_and_keeps_newer_native_entry() {
    for newer in [false, true] {
        let (_tmp, env) = make_env();
        let file = previous_codex_repl(&env);
        let mut raw = fs::read_to_string(&file).unwrap();
        if newer {
            raw.push_str("\n[mcp_servers.node_repl]\ncommand = '/Applications/Codex.app/Contents/Resources/cua_node/bin/node_repl'\nargs = ['newer']\n");
            fs::write(&file, raw).unwrap();
        }
        for _ in 0..2 {
            let graph = ops::refresh_agents_with(&env, &offline).unwrap();
            assert!(graph.apply_errors.is_empty(), "{:?}", graph.apply_errors);
            assert!(
                graph.packages.is_empty() && graph.configs.is_empty() && graph.edges.is_empty()
            );
            let text = fs::read_to_string(&file).unwrap();
            assert!(text.contains("# keep"));
            let doc: toml::Value = toml::from_str(&text).unwrap();
            assert!(doc["mcp_servers"].get("icydog-node_repl").is_none());
            let node = &doc["mcp_servers"]["node_repl"];
            if newer {
                assert_eq!(node["args"][0].as_str(), Some("newer"));
            } else {
                assert_eq!(node["env"]["EXAMPLE"].as_str(), Some("keep"));
            }
            let state = icydog_core::state::load_state_from(&env.paths).unwrap();
            assert!(state.adopted_mcps.is_empty());
        }
    }
}

#[test]
fn refresh_never_replaces_a_user_edited_codex_repl_alias() {
    let (_tmp, env) = make_env();
    let file = previous_codex_repl(&env);
    let changed = fs::read_to_string(&file)
        .unwrap()
        .replace("EXAMPLE", "EDITED");
    fs::write(&file, &changed).unwrap();
    let graph = ops::refresh_agents_with(&env, &offline).unwrap();
    assert!(!graph.apply_errors.is_empty());
    assert_eq!(graph.packages.len(), 1);
    assert_eq!(fs::read_to_string(file).unwrap(), changed);
}

#[test]
fn self_mcp_entry_follows_config_lifecycle() {
    let (_tmp, env) = make_env();
    fs::create_dir_all(env.real_home.join(".claude")).unwrap();
    let claude_json = env.home.join(".claude.json");
    let command = std::path::Path::new("C:/icydog/icydog-desktop.exe");
    ops::register_self_mcp(&env, command);
    let doc: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&claude_json).unwrap()).unwrap();
    assert_eq!(doc["mcpServers"]["icydog"]["command"], "C:/icydog/icydog-desktop.exe");

    // Disabling removes the managed entry; re-enabling restores it.
    ops::set_config_enabled(&env, "icydog", false).unwrap();
    let doc: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&claude_json).unwrap()).unwrap();
    assert!(doc["mcpServers"].get("icydog").is_none());
    ops::set_config_enabled(&env, "icydog", true).unwrap();
    let doc: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&claude_json).unwrap()).unwrap();
    assert_eq!(doc["mcpServers"]["icydog"]["command"], "C:/icydog/icydog-desktop.exe");

    // Unbinding removes the entry from that agent.
    ops::unbind_agent_config(&env, "claude-code:global", "icydog").unwrap();
    let doc: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&claude_json).unwrap()).unwrap();
    assert!(doc["mcpServers"].get("icydog").is_none());
    let graph = ops::get_graph(&env).unwrap();
    let agent = graph
        .agents
        .iter()
        .find(|a| a.id == "agent:claude-code:global")
        .unwrap();
    assert!(agent.configs.is_empty());
}

#[test]
fn importing_package_named_icydog_is_rejected() {
    let (tmp, env) = make_env();
    let mcp_src = tmp.path().join("src-mcp");
    write_mcp(&mcp_src, "icydog");
    let err = ops::import_package(
        &env,
        &mcp_src.to_string_lossy(),
        Some("icydog".to_string()),
        None,
    )
    .unwrap_err();
    assert!(err.to_string().contains("reserved"));
}

#[test]
fn refresh_does_not_adopt_self_mcp_entry() {
    let (_tmp, env) = make_env();
    fs::create_dir_all(env.real_home.join(".claude")).unwrap();
    let claude_json = env.home.join(".claude.json");
    fs::write(
        &claude_json,
        r#"{"mcpServers":{"icydog":{"command":"C:/icydog/icydog-desktop.exe","args":["mcp"]},"other":{"command":"npx","args":["other-mcp"]}}}"#,
    )
    .unwrap();

    let graph = ops::refresh_agents_with(&env, &offline).unwrap();
    assert!(!graph.packages.iter().any(|p| p.name == "icydog"));
    assert!(graph.packages.iter().any(|p| p.name == "other"));
    let doc: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&claude_json).unwrap()).unwrap();
    assert_eq!(
        doc["mcpServers"]["icydog"]["command"],
        "C:/icydog/icydog-desktop.exe"
    );
}

#[test]
fn migrates_legacy_versioned_state() {
    let (_tmp, env) = make_env();
    let store_version = env.paths.store_dir().join("demo").join("1.0.0");
    fs::create_dir_all(&store_version).unwrap();
    fs::write(store_version.join("SKILL.md"), "legacy skill").unwrap();
    fs::create_dir_all(env.paths.root.as_path()).unwrap();
    let legacy = r#"
schema_version = 1

[packages.demo]
kind = "skill"

[packages.demo.source]
type = "local"
path = "D:\\src\\demo"

[packages.demo.versions."1.0.0"]
digest = "sha256:legacy"
commit = "abc123"

[configs.demo-cfg]
package = "demo"
version = "1.0.0"
enabled = true

[agents.'claude-code:global']
client = "claude-code"
scope = "global"
configs = ["demo-cfg"]
"#;
    fs::write(env.paths.state_file(), legacy).unwrap();
    let graph = ops::get_graph(&env).unwrap();
    assert_eq!(graph.packages.len(), 1);
    assert_eq!(graph.packages[0].digest, "sha256:legacy");
    assert_eq!(graph.packages[0].commit.as_deref(), Some("abc123"));
    assert_eq!(graph.configs[0].package, "demo");
    assert!(env.paths.store_dir().join("demo").join("SKILL.md").is_file());
}

#[test]
fn config_can_toggle_individual_skills() {
    let (tmp, env) = make_env();
    let skills_root = tmp.path().join("skills");
    let alpha = skills_root.join("bundle-alpha");
    let beta = skills_root.join("bundle-beta");
    fs::create_dir_all(&alpha).unwrap();
    fs::write(
        alpha.join("SKILL.md"),
        "---\nname: bundle-alpha\ndescription: \"Alpha 功能\"\n---\n\nSee ../bundle-beta/SKILL.md\n",
    )
    .unwrap();
    fs::create_dir_all(&beta).unwrap();
    fs::write(
        beta.join("SKILL.md"),
        "---\nname: bundle-beta\ndescription: >\n  Beta folded\n  description\n---\n\nHello\n",
    )
    .unwrap();

    let imported = ops::import_package(&env, &skills_root.to_string_lossy(), None, None).unwrap();
    assert!(imported.already_imported_into.is_none());
    let graph = ops::get_graph(&env).unwrap();
    let pkg = &graph.packages[0];
    assert_eq!(pkg.name, "bundle");
    assert_eq!(
        pkg.skill_descriptions.get("bundle-alpha").map(String::as_str),
        Some("Alpha 功能")
    );
    assert_eq!(
        pkg.skill_descriptions.get("bundle-beta").map(String::as_str),
        Some("Beta folded description")
    );

    let project = tmp.path().join("project");
    fs::create_dir_all(&project).unwrap();
    mark_project_used(&env, &project, &["claude-code", "kimi-code"]);
    ops::add_project_agent(&env, &project.to_string_lossy()).unwrap();
    let agent_id = format!(
        "{}:project:{}",
        icydog_core::adapters::CLIENT_ALL,
        icydog_core::store::path_string(&project.canonicalize().unwrap())
    );
    ops::create_config(&env, "bundle-cfg", "bundle").unwrap();
    ops::bind_agent_config(&env, &agent_id, "bundle-cfg").unwrap();
    let skills_dir = project.join(".claude").join("skills");
    assert!(skills_dir.join("bundle-alpha").join("SKILL.md").is_file());
    assert!(skills_dir.join("bundle-beta").join("SKILL.md").is_file());

    let graph = ops::set_config_skill_enabled(&env, "bundle-cfg", "bundle-beta", false).unwrap();
    assert_eq!(graph.configs[0].disabled_skills, vec!["bundle-beta"]);
    assert!(skills_dir.join("bundle-alpha").join("SKILL.md").is_file());
    assert!(!skills_dir.join("bundle-beta").exists());
    let agent = graph
        .agents
        .iter()
        .find(|a| a.id == format!("agent:{agent_id}"))
        .unwrap();
    assert_eq!(agent.status, "ok");

    assert!(ops::set_config_skill_enabled(&env, "bundle-cfg", "nope", false).is_err());

    let graph = ops::set_config_skill_enabled(&env, "bundle-cfg", "bundle-alpha", false).unwrap();
    let agent = graph
        .agents
        .iter()
        .find(|a| a.id == format!("agent:{agent_id}"))
        .unwrap();
    assert_eq!(agent.status, "empty");
    assert!(!skills_dir.join("bundle-alpha").exists());

    let graph = ops::set_config_skill_enabled(&env, "bundle-cfg", "bundle-alpha", true).unwrap();
    assert!(graph.configs[0].disabled_skills.contains(&"bundle-beta".to_string()));
    assert!(!graph.configs[0].disabled_skills.contains(&"bundle-alpha".to_string()));
    assert!(skills_dir.join("bundle-alpha").join("SKILL.md").is_file());
    assert!(!skills_dir.join("bundle-beta").exists());
}

#[test]
fn rename_config_updates_agent_bindings() {
    let (tmp, env) = make_env();
    let skill_src = tmp.path().join("src-skill");
    write_skill(&skill_src, "demo");
    ops::import_package(
        &env,
        &skill_src.to_string_lossy(),
        Some("demo".to_string()),
        None,
    )
    .unwrap();
    let project = tmp.path().join("project");
    fs::create_dir_all(&project).unwrap();
    mark_project_used(&env, &project, &["claude-code", "kimi-code"]);
    ops::add_project_agent(&env, &project.to_string_lossy()).unwrap();
    let agent_id = format!(
        "{}:project:{}",
        icydog_core::adapters::CLIENT_ALL,
        icydog_core::store::path_string(&project.canonicalize().unwrap())
    );
    ops::create_config(&env, "old-cfg", "demo").unwrap();
    ops::bind_agent_config(&env, &agent_id, "old-cfg").unwrap();

    let graph = ops::rename_config(&env, "old-cfg", "new-cfg").unwrap();
    assert_eq!(graph.configs.len(), 1);
    assert_eq!(graph.configs[0].name, "new-cfg");
    assert_eq!(graph.configs[0].id, "cfg:new-cfg");
    let agent = graph
        .agents
        .iter()
        .find(|a| a.id == format!("agent:{agent_id}"))
        .unwrap();
    assert_eq!(agent.configs, vec!["new-cfg"]);
    assert!(project
        .join(".claude")
        .join("skills")
        .join("demo")
        .join("SKILL.md")
        .is_file());

    assert!(ops::rename_config(&env, "missing", "x").is_err());
    ops::create_config(&env, "other", "demo").unwrap();
    assert!(ops::rename_config(&env, "new-cfg", "other").is_err());
    assert!(ops::rename_config(&env, "new-cfg", "new-cfg").is_err());
}

#[test]
fn imports_plugin_root_with_nested_skill_collection() {
    let (tmp, env) = make_env();
    let repo = tmp.path().join("ui-ux-pro-max-skill");
    fs::create_dir_all(repo.join(".claude-plugin")).unwrap();
    fs::write(
        repo.join(".claude-plugin/plugin.json"),
        r#"{ "name": "ui-ux-pro-max", "skills": "./.claude/skills/" }"#,
    )
    .unwrap();
    let skills = repo.join(".claude/skills");
    write_skill(&skills.join("ui-ux-pro-max"), "ui-ux-pro-max");
    write_skill(&skills.join("brand"), "brand");

    let outcome = ops::import_package(&env, &repo.to_string_lossy(), None, None).unwrap();
    assert!(outcome.already_imported_into.is_none());
    let graph = ops::get_graph(&env).unwrap();
    assert_eq!(graph.packages.len(), 1);
    let pkg = &graph.packages[0];
    assert_eq!(pkg.name, "ui-ux-pro-max");
    assert_eq!(pkg.kind, icydog_core::model::PackageKind::Skill);
    assert_eq!(pkg.skill_names, vec!["brand", "ui-ux-pro-max"]);
    let store_root = env.paths.store_dir().join("ui-ux-pro-max");
    assert!(store_root.join("ui-ux-pro-max").join("SKILL.md").is_file());
    assert!(store_root.join("brand").join("SKILL.md").is_file());
}

#[test]
fn imports_repo_root_by_discovering_standard_skills_dir() {
    let (tmp, env) = make_env();
    let repo = tmp.path().join("my-skill-repo");
    let skills = repo.join(".claude/skills");
    write_skill(&skills.join("foo"), "foo");
    write_skill(&skills.join("bar"), "bar");

    ops::import_package(&env, &repo.to_string_lossy(), None, None).unwrap();
    let graph = ops::get_graph(&env).unwrap();
    let pkg = &graph.packages[0];
    assert_eq!(pkg.name, "my-skill-repo");
    assert_eq!(pkg.skill_names, vec!["bar", "foo"]);
}

#[test]
fn accepts_unicode_package_and_config_names() {
    let (tmp, env) = make_env();
    let skill_src = tmp.path().join("src-skill");
    write_skill(&skill_src, "web");
    ops::import_package(
        &env,
        &skill_src.to_string_lossy(),
        Some("web设计".to_string()),
        None,
    )
    .unwrap();
    ops::create_config(&env, "默认配置", "web设计").unwrap();
    let graph = ops::get_graph(&env).unwrap();
    assert_eq!(graph.packages[0].name, "web设计");
    assert_eq!(graph.configs[0].name, "默认配置");
}

#[test]
fn parses_launch_command_inputs() {
    use icydog_core::store::{command_package_name, command_repo, command_tokens};

    assert!(command_tokens("https://github.com/tavily-ai/tavily-mcp").is_none());
    assert!(command_tokens("owner/repo").is_none());
    assert!(command_tokens("npx -y tavily-mcp@latest").is_some());
    assert_eq!(
        command_package_name("npx -y tavily-mcp@latest"),
        "tavily-mcp"
    );
    assert_eq!(command_package_name("uvx mcp-server-fetch"), "mcp-server-fetch");

    let tokens = command_tokens("npx -y tavily-mcp@latest").unwrap();
    assert!(command_repo(&tokens).is_none());
    let tokens = command_tokens("npx -y @scope/pkg").unwrap();
    assert!(command_repo(&tokens).is_none());
    let tokens = command_tokens("npx -y some-server D:/work/data").unwrap();
    assert!(command_repo(&tokens).is_none());
    let tokens = command_tokens("npx skills add https://github.com/foo/bar").unwrap();
    assert_eq!(
        command_repo(&tokens).as_deref(),
        Some("https://github.com/foo/bar")
    );
    let tokens = command_tokens("npx skills add foo/bar").unwrap();
    assert_eq!(command_repo(&tokens).as_deref(), Some("foo/bar"));
}

#[test]
fn imports_launch_command_as_mcp_package() {
    let (_tmp, env) = make_env();
    let outcome = ops::import_package(&env, "npx -y tavily-mcp@latest", None, None).unwrap();
    assert!(outcome.already_imported_into.is_none());
    assert_eq!(outcome.created_config.as_deref(), Some("tavily-mcp"));
    let graph = ops::get_graph(&env).unwrap();
    assert_eq!(graph.packages.len(), 1);
    let pkg = &graph.packages[0];
    assert_eq!(pkg.name, "tavily-mcp");
    assert_eq!(pkg.kind, icydog_core::model::PackageKind::Mcp);
    let manifest =
        icydog_core::store::mcp_manifest(&env.paths.store_dir().join("tavily-mcp")).unwrap();
    assert_eq!(manifest["command"], "npx");
    assert_eq!(manifest["args"][0], "-y");
    assert_eq!(manifest["args"][1], "tavily-mcp@latest");
    // Importing an MCP package creates a default config ready to bind.
    assert_eq!(graph.configs.len(), 1);
    assert_eq!(graph.configs[0].name, "tavily-mcp");
    assert_eq!(graph.configs[0].package, "tavily-mcp");
    assert!(graph.configs[0].enabled);

    // Re-importing (updating) does not create a second config.
    let updated = ops::import_package(&env, "npx -y tavily-mcp@latest", None, None).unwrap();
    assert!(updated.created_config.is_none());
    assert_eq!(ops::get_graph(&env).unwrap().configs.len(), 1);
}

#[test]
fn mcp_package_has_single_config_named_after_package() {
    let (tmp, env) = make_env();
    let mcp_src = tmp.path().join("src-mcp");
    write_mcp(&mcp_src, "demo-mcp");
    ops::import_package(
        &env,
        &mcp_src.to_string_lossy(),
        Some("demo-mcp".to_string()),
        None,
    )
    .unwrap();
    let graph = ops::get_graph(&env).unwrap();
    assert_eq!(graph.configs.len(), 1);
    assert_eq!(graph.configs[0].name, "demo-mcp");
    assert_eq!(graph.configs[0].package, "demo-mcp");

    assert!(ops::create_config(&env, "demo-mcp-2", "demo-mcp").is_err());
    assert!(ops::create_config(&env, "demo-mcp", "demo-mcp").is_err());
    assert!(ops::rename_config(&env, "demo-mcp", "renamed").is_err());

    // Deleting and recreating is only allowed with the package name itself.
    ops::delete_config(&env, "demo-mcp").unwrap();
    assert!(ops::create_config(&env, "other", "demo-mcp").is_err());
    let graph = ops::create_config(&env, "demo-mcp", "demo-mcp").unwrap();
    assert_eq!(graph.configs.len(), 1);
    assert_eq!(graph.configs[0].name, "demo-mcp");
}

#[test]
fn migrates_mcp_configs_to_single_package_named_config() {
    let (_tmp, env) = make_env();
    fs::create_dir_all(env.paths.root.as_path()).unwrap();
    let legacy = r#"
schema_version = 3

[packages.tavily]
kind = "mcp"
digest = "sha256:legacy"

[packages.tavily.source]
type = "local"
path = "D:\\src\\tavily"

[configs.tavily-default]
package = "tavily"
enabled = false

[configs.tavily-extra]
package = "tavily"
enabled = true

[agents.'claude-code:global']
client = "claude-code"
scope = "global"
configs = ["tavily-default"]

[agents.'kimi-code:global']
client = "kimi-code"
scope = "global"
configs = ["tavily-extra"]
"#;
    fs::write(env.paths.state_file(), legacy).unwrap();
    let state = ops::get_state(&env).unwrap();
    assert_eq!(state.schema_version, icydog_core::model::SCHEMA_VERSION);
    assert_eq!(state.configs.len(), 1);
    assert!(state.configs["tavily"].enabled);
    assert_eq!(state.configs["tavily"].package, "tavily");
    assert_eq!(state.agents["claude-code:global"].configs, vec!["tavily"]);
    assert_eq!(state.agents["kimi-code:global"].configs, vec!["tavily"]);
}

#[test]
fn infers_mcp_command_from_readme_config() {
    let (tmp, env) = make_env();
    let repo = tmp.path().join("tavily-mcp");
    fs::create_dir_all(&repo).unwrap();
    fs::write(
        repo.join("README.md"),
        "# Tavily\n\n```json\n{\n  \"mcpServers\": {\n    \"tavily-mcp\": {\n      \"command\": \"npx\",\n      \"args\": [\"-y\", \"tavily-mcp@latest\"],\n      \"env\": { \"TAVILY_API_KEY\": \"your-api-key-here\" }\n    }\n  }\n}\n```\n",
    )
    .unwrap();

    ops::import_package(&env, &repo.to_string_lossy(), None, None).unwrap();
    let graph = ops::get_graph(&env).unwrap();
    let pkg = &graph.packages[0];
    assert_eq!(pkg.kind, icydog_core::model::PackageKind::Mcp);
    assert_eq!(pkg.name, "tavily-mcp");
    let manifest =
        icydog_core::store::mcp_manifest(&env.paths.store_dir().join("tavily-mcp")).unwrap();
    assert_eq!(manifest["command"], "npx");
    assert_eq!(manifest["args"][1], "tavily-mcp@latest");
    assert_eq!(manifest["env"]["TAVILY_API_KEY"], "your-api-key-here");
}

#[test]
fn infers_mcp_command_from_package_json() {
    let (tmp, env) = make_env();
    let repo = tmp.path().join("demo-mcp-server");
    fs::create_dir_all(&repo).unwrap();
    fs::write(
        repo.join("package.json"),
        "{\n  \"name\": \"demo-mcp-server\",\n  \"version\": \"1.0.0\",\n  \"bin\": { \"demo-mcp-server\": \"build/index.js\" },\n  \"dependencies\": { \"@modelcontextprotocol/sdk\": \"^1.0.0\" }\n}\n",
    )
    .unwrap();

    ops::import_package(&env, &repo.to_string_lossy(), None, None).unwrap();
    let graph = ops::get_graph(&env).unwrap();
    let pkg = &graph.packages[0];
    assert_eq!(pkg.kind, icydog_core::model::PackageKind::Mcp);
    assert_eq!(pkg.name, "demo-mcp-server");
    let manifest =
        icydog_core::store::mcp_manifest(&env.paths.store_dir().join("demo-mcp-server")).unwrap();
    assert_eq!(manifest["command"], "npx");
    assert_eq!(manifest["args"][1], "demo-mcp-server");
}

#[test]
fn missing_project_dir_is_not_recreated_and_agent_can_be_deleted() {
    let (tmp, env) = make_env();
    let skill_src = tmp.path().join("src-skill");
    write_skill(&skill_src, "demo");
    ops::import_package(
        &env,
        &skill_src.to_string_lossy(),
        Some("demo".to_string()),
        None,
    )
    .unwrap();
    let project = tmp.path().join("project");
    fs::create_dir_all(&project).unwrap();
    mark_project_used(&env, &project, &["claude-code", "kimi-code"]);
    ops::add_project_agent(&env, &project.to_string_lossy()).unwrap();
    let agent_id = format!(
        "{}:project:{}",
        icydog_core::adapters::CLIENT_ALL,
        icydog_core::store::path_string(&project.canonicalize().unwrap())
    );
    ops::create_config(&env, "cfg", "demo").unwrap();
    ops::bind_agent_config(&env, &agent_id, "cfg").unwrap();
    assert!(project.join(".claude").join("skills").join("demo").exists());

    fs::remove_dir_all(&project).unwrap();

    let graph = ops::get_graph(&env).unwrap();
    let agent = graph
        .agents
        .iter()
        .find(|a| a.id == format!("agent:{agent_id}"))
        .unwrap();
    assert_eq!(agent.status, "missing");
    assert!(agent
        .message
        .as_deref()
        .unwrap_or_default()
        .contains("项目目录不存在"));

    let report = ops::apply_all(&env).unwrap();
    assert!(report.errors.is_empty());
    assert!(!project.exists());

    ops::delete_agent(&env, &agent_id).unwrap();
    let graph = ops::get_graph(&env).unwrap();
    assert!(!graph.agents.iter().any(|a| a.id == format!("agent:{agent_id}")));
    assert!(!project.exists());
}

#[test]
fn project_exclude_tracks_managed_links() {
    let (tmp, env) = make_env();
    let skill_src = tmp.path().join("src-skill");
    write_skill(&skill_src, "demo");
    ops::import_package(
        &env,
        &skill_src.to_string_lossy(),
        Some("demo".to_string()),
        None,
    )
    .unwrap();
    let project = tmp.path().join("project");
    fs::create_dir_all(project.join(".git").join("info")).unwrap();
    fs::write(project.join(".git/info/exclude"), "# local ignores\n").unwrap();
    mark_project_used(&env, &project, &["claude-code", "kimi-code"]);
    ops::add_project_agent(&env, &project.to_string_lossy()).unwrap();
    let agent_id = format!(
        "{}:project:{}",
        icydog_core::adapters::CLIENT_ALL,
        icydog_core::store::path_string(&project.canonicalize().unwrap())
    );
    ops::create_config(&env, "cfg", "demo").unwrap();
    ops::bind_agent_config(&env, &agent_id, "cfg").unwrap();

    let exclude = project.join(".git/info/exclude");
    let entry = "/.claude/skills/demo";
    let kimi_entry = "/.kimi-code/skills/demo";
    let text = fs::read_to_string(&exclude).unwrap();
    assert!(text.contains("# local ignores"));
    assert_eq!(text.lines().filter(|line| line.trim() == entry).count(), 1);
    assert_eq!(text.lines().filter(|line| line.trim() == kimi_entry).count(), 1);

    ops::set_config_enabled(&env, "cfg", false).unwrap();
    let text = fs::read_to_string(&exclude).unwrap();
    assert!(text.contains("# local ignores"));
    assert!(!text.lines().any(|line| line.trim() == entry));
    assert!(!text.lines().any(|line| line.trim() == kimi_entry));

    ops::set_config_enabled(&env, "cfg", true).unwrap();
    let text = fs::read_to_string(&exclude).unwrap();
    assert_eq!(text.lines().filter(|line| line.trim() == entry).count(), 1);
    assert_eq!(text.lines().filter(|line| line.trim() == kimi_entry).count(), 1);
}

fn check_exclude_round_trip(original: &[u8]) {
    let (tmp, env) = make_env();
    let skill_src = tmp.path().join("src-skill");
    write_skill(&skill_src, "demo");
    ops::import_package(&env, &skill_src.to_string_lossy(), Some("demo".to_string()), None)
        .unwrap();
    let project = tmp.path().join("project");
    let exclude = project.join(".git/info/exclude");
    fs::create_dir_all(exclude.parent().unwrap()).unwrap();
    fs::write(&exclude, original).unwrap();
    mark_project_used(&env, &project, &["claude-code", "kimi-code"]);
    ops::add_project_agent(&env, &project.to_string_lossy()).unwrap();
    let agent_id = format!(
        "{}:project:{}",
        icydog_core::adapters::CLIENT_ALL,
        icydog_core::store::path_string(&project.canonicalize().unwrap())
    );
    ops::create_config(&env, "cfg", "demo").unwrap();
    ops::bind_agent_config(&env, &agent_id, "cfg").unwrap();
    let bound = fs::read(&exclude).unwrap();
    assert!(bound.windows(original.len()).any(|w| w == original));
    let text = String::from_utf8_lossy(&bound);
    for path in ["/.claude/skills/demo", "/.kimi-code/skills/demo"] {
        assert_eq!(text.lines().filter(|line| *line == path).count(), 1);
    }
    assert!(ops::apply_all(&env).unwrap().errors.is_empty());
    assert_eq!(fs::read(&exclude).unwrap(), bound);
    ops::unbind_agent_config(&env, &agent_id, "cfg").unwrap();
    assert_eq!(fs::read(&exclude).unwrap(), original);
}

#[test]
fn project_exclude_preserves_existing_user_rule() {
    check_exclude_round_trip(b"# existing rule\n/.claude/skills/demo\n");
}

#[test]
fn project_exclude_preserves_bytes_and_missing_final_newline() {
    check_exclude_round_trip(b"# local \xff\r\n*.log");
}

#[test]
fn project_exclude_supports_gitdir_file() {
    let (tmp, env) = make_env();
    let skill_src = tmp.path().join("src-skill");
    write_skill(&skill_src, "demo");
    ops::import_package(
        &env,
        &skill_src.to_string_lossy(),
        Some("demo".to_string()),
        None,
    )
    .unwrap();
    let git_dir = tmp.path().join("worktree-git-dir");
    fs::create_dir_all(git_dir.join("info")).unwrap();
    let project = tmp.path().join("project");
    fs::create_dir_all(&project).unwrap();
    fs::write(
        project.join(".git"),
        format!("gitdir: {}\n", git_dir.display()),
    )
    .unwrap();
    mark_project_used(&env, &project, &["claude-code", "kimi-code"]);
    ops::add_project_agent(&env, &project.to_string_lossy()).unwrap();
    let agent_id = format!(
        "{}:project:{}",
        icydog_core::adapters::CLIENT_ALL,
        icydog_core::store::path_string(&project.canonicalize().unwrap())
    );
    ops::create_config(&env, "cfg", "demo").unwrap();
    ops::bind_agent_config(&env, &agent_id, "cfg").unwrap();

    let text = fs::read_to_string(git_dir.join("info/exclude")).unwrap();
    assert!(text.contains("/.claude/skills/demo"), "{text}");
    assert!(text.contains("/.kimi-code/skills/demo"), "{text}");
}

#[test]
fn mcp_collision_preserves_existing_codex_entry_on_bind_apply_and_unbind() {
    let (tmp, env) = make_env();
    fs::create_dir_all(env.real_home.join(".codex")).unwrap();
    let file = env.home.join(".codex/config.toml");
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    let user = "[mcp_servers.icydog-demo]\ncommand = 'manual'\nargs = ['keep']\n";
    fs::write(&file, user).unwrap();
    let src = tmp.path().join("demo");
    write_mcp(&src, "demo");
    ops::import_package(&env, &src.to_string_lossy(), None, None).unwrap();
    assert_eq!(fs::read_to_string(&file).unwrap(), user);
    let graph = ops::bind_agent_config(&env, "codex:global", "demo").unwrap();
    assert_eq!(fs::read_to_string(&file).unwrap(), user);
    assert_eq!(graph.agents[0].status, "conflict");
    assert!(!graph.apply_errors.is_empty());
    assert!(!ops::doctor(&env, true).unwrap().errors.is_empty());
    ops::unbind_agent_config(&env, "codex:global", "demo").unwrap();
    ops::prepare_uninstall(&env).unwrap();
    assert_eq!(fs::read_to_string(file).unwrap(), user);
}

#[test]
fn mcp_collision_import_never_claims_an_identical_unbound_entry() {
    let (tmp, env) = make_env();
    fs::create_dir_all(env.real_home.join(".codex")).unwrap();
    let file = env.home.join(".codex/config.toml");
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    let user = "[mcp_servers.icydog-demo]\ncommand = 'echo'\nargs = ['hello']\n";
    fs::write(&file, user).unwrap();
    let src = tmp.path().join("demo");
    write_mcp(&src, "demo");
    assert!(ops::import_package(&env, &src.to_string_lossy(), None, None).is_err());
    assert!(!env.paths.store_dir().join("demo").exists());
    assert_eq!(fs::read_to_string(&file).unwrap(), user);

    // A different manifest may be imported but must not claim the manual entry.
    fs::write(src.join("mcp.toml"), "command = 'other'\n").unwrap();
    ops::import_package(&env, &src.to_string_lossy(), None, None).unwrap();
    write_mcp(&src, "demo");
    assert!(ops::check_package_update(&env, "demo").is_err());
    assert!(ops::import_package(&env, &src.to_string_lossy(), None, None).is_err());
    assert!(ops::apply_all(&env).unwrap().errors.is_empty());
    ops::delete_agent(&env, "codex:global").unwrap();
    assert!(ops::check_package_update(&env, "demo").is_err());
    ops::prepare_uninstall(&env).unwrap();
    assert_eq!(fs::read_to_string(&file).unwrap(), user);
}

#[test]
fn mcp_collision_blocks_update_and_reimport_before_any_client_changes() {
    let (tmp, env) = make_env();
    fs::create_dir_all(env.real_home.join(".claude")).unwrap();
    fs::create_dir_all(env.real_home.join(".gemini")).unwrap();
    // Claude sorts first. A later failure in Gemini must not update Claude.
    let other = env.home.join(".claude.json");
    let file = env.home.join(".gemini/settings.json");
    let src = tmp.path().join("demo");
    write_mcp(&src, "demo");
    ops::import_package(&env, &src.to_string_lossy(), None, None).unwrap();
    ops::bind_agent_config(&env, "claude-code:global", "demo").unwrap();
    ops::bind_agent_config(&env, "gemini-cli:global", "demo").unwrap();
    let user = r#"{"mcpServers":{"icydog-demo":{"command":"custom","env":{"KEEP":"1"}}}}"#;
    let original = fs::read(&file).unwrap();
    let untouched = fs::read(&other).unwrap();
    let stored = env.paths.store_dir().join("demo/mcp.toml");
    let manifest = fs::read(&stored).unwrap();
    let state = fs::read(env.paths.state_file()).unwrap();
    fs::write(src.join("mcp.toml"), "command = 'version2'\n").unwrap();
    for contents in ["not json", user] {
        fs::write(&file, contents).unwrap();
        assert!(ops::check_package_update(&env, "demo").is_err());
        assert!(ops::import_package(&env, &src.to_string_lossy(), None, None).is_err());
        assert_eq!(fs::read_to_string(&file).unwrap(), contents);
        assert_eq!(fs::read(&other).unwrap(), untouched);
        assert_eq!(fs::read(&stored).unwrap(), manifest);
        assert_eq!(fs::read(env.paths.state_file()).unwrap(), state);
    }
    fs::write(&file, original).unwrap();
    for (reimport, command) in [(false, "version2"), (true, "version3")] {
        fs::write(src.join("mcp.toml"), format!("command = '{command}'\n")).unwrap();
        let graph = if reimport {
            ops::import_package(&env, &src.to_string_lossy(), None, None).unwrap().snapshot
        } else {
            ops::check_package_update(&env, "demo").unwrap().snapshot
        };
        assert!(graph.apply_errors.is_empty());
        for path in [&file, &other] {
            let doc: serde_json::Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
            assert_eq!(doc["mcpServers"]["icydog-demo"]["command"], command);
        }
    }
    fs::write(&file, user).unwrap();
    ops::set_config_enabled(&env, "demo", false).unwrap();
    assert_eq!(fs::read_to_string(&file).unwrap(), user);
    ops::set_config_enabled(&env, "demo", true).unwrap();
    ops::restore_all(&env).unwrap();
    assert_eq!(fs::read_to_string(file).unwrap(), user);
}

#[test]
fn mcp_collision_update_checks_other_bindings_for_the_same_agent() {
    let (tmp, env) = make_env();
    fs::create_dir_all(env.real_home.join(".claude")).unwrap();
    let file = env.home.join(".claude.json");
    for name in ["first", "second"] {
        let src = tmp.path().join(name);
        write_mcp(&src, name);
        ops::import_package(&env, &src.to_string_lossy(), None, None).unwrap();
        ops::bind_agent_config(&env, "claude-code:global", name).unwrap();
    }
    let original = fs::read(&file).unwrap();
    let mut doc: serde_json::Value = serde_json::from_slice(&original).unwrap();
    doc["mcpServers"]["icydog-second"]["command"] = serde_json::json!("manual");
    let edited = serde_json::to_vec(&doc).unwrap();
    fs::write(&file, &edited).unwrap();
    let first = tmp.path().join("first/mcp.toml");
    let stored = env.paths.store_dir().join("first/mcp.toml");
    let manifest = fs::read(&stored).unwrap();
    fs::write(first, "command = 'version2'\n").unwrap();
    assert!(ops::check_package_update(&env, "first").is_err());
    assert_eq!(fs::read(&file).unwrap(), edited);
    assert_eq!(fs::read(&stored).unwrap(), manifest);
    fs::write(&file, original).unwrap();
    assert!(ops::apply_all(&env).unwrap().errors.is_empty());
    assert!(ops::check_package_update(&env, "first").unwrap().updated);
    assert!(fs::read_to_string(file).unwrap().contains("version2"));
}

#[test]
fn mcp_collision_offline_project_keeps_previous_snapshot_for_retry() {
    let (tmp, env) = make_env();
    let project = tmp.path().join("site");
    let moved = tmp.path().join("site-offline");
    fs::create_dir(&project).unwrap();
    mark_project_used(&env, &project, &["claude-code"]);
    let src = tmp.path().join("demo");
    write_mcp(&src, "demo");
    ops::import_package(&env, &src.to_string_lossy(), None, None).unwrap();
    let graph = ops::connect_config_to_project(&env, "demo", &project.to_string_lossy()).unwrap();
    let node = graph.agents.iter().find(|a| a.id.contains(":project:")).unwrap();
    let agent_id = node.id.strip_prefix("agent:").unwrap();
    let stored = env.paths.store_dir().join("demo/mcp.toml");
    let native = project.join(".mcp.json");
    let original = fs::read(&native).unwrap();
    let manifest = fs::read(&stored).unwrap();
    fs::rename(&project, &moved).unwrap();
    fs::write(src.join("mcp.toml"), "command = 'version2'\n").unwrap();
    assert!(ops::check_package_update(&env, "demo").is_err());
    assert!(ops::import_package(&env, &src.to_string_lossy(), None, None).is_err());
    assert_eq!(fs::read(&stored).unwrap(), manifest);
    assert_eq!(fs::read(moved.join(".mcp.json")).unwrap(), original);
    assert!(!project.exists());
    fs::rename(&moved, &project).unwrap();
    assert!(ops::apply_all(&env).unwrap().errors.is_empty());
    assert_eq!(fs::read(&native).unwrap(), original);
    let update = ops::check_package_update(&env, "demo").unwrap();
    assert!(update.updated && update.snapshot.apply_errors.is_empty());
    assert!(fs::read_to_string(&native).unwrap().contains("version2"));
    ops::set_config_enabled(&env, "demo", false).unwrap();
    assert!(!native.exists());
    ops::set_config_enabled(&env, "demo", true).unwrap();
    assert!(fs::read_to_string(&native).unwrap().contains("version2"));
    ops::unbind_agent_config(&env, agent_id, "demo").unwrap();
    assert!(!native.exists());
}

#[test]
fn mcp_collision_preflights_every_project_client_before_writing() {
    let (tmp, env) = make_env();
    let project = tmp.path().join("project");
    fs::create_dir(&project).unwrap();
    mark_project_used(&env, &project, &["claude-code", "kimi-code"]);
    let src = tmp.path().join("demo");
    write_mcp(&src, "demo");
    ops::import_package(&env, &src.to_string_lossy(), None, None).unwrap();
    let file = project.join(".mcp.json");
    let user = r#"{"mcpServers":{"icydog-demo":{"command":"manual"}}}"#;
    fs::write(&file, user).unwrap();
    let graph = ops::connect_config_to_project(&env, "demo", &project.to_string_lossy()).unwrap();
    assert!(!graph.apply_errors.is_empty());
    assert_eq!(fs::read_to_string(&file).unwrap(), user);
    assert!(!project.join(".kimi-code/mcp.json").exists());
    fs::write(&file, "{}").unwrap();
    assert!(ops::apply_all(&env).unwrap().errors.is_empty());
    assert!(fs::read_to_string(&file).unwrap().contains("icydog-demo"));

    // The client stops using the project immediately before the package update.
    fs::write(env.real_home.join(".claude.json"), r#"{"projects":{}}"#).unwrap();
    fs::write(src.join("mcp.toml"), "command = 'updated'\n").unwrap();
    let update = ops::check_package_update(&env, "demo").unwrap();
    assert!(update.snapshot.apply_errors.is_empty());
    assert!(!file.exists());
    assert!(fs::read_to_string(project.join(".kimi-code/mcp.json")).unwrap().contains("updated"));
}

#[test]
fn snapshot_collision_preserves_unregistered_directory() {
    let (tmp, env) = make_env();
    let prior = env.paths.store_dir().join("demo");
    write_skill(&prior, "original");
    let original = fs::read(prior.join("SKILL.md")).unwrap();
    let src = tmp.path().join("demo");
    write_skill(&src, "replacement");
    assert!(ops::import_package(&env, &src.to_string_lossy(), None, None).is_err());
    assert_eq!(fs::read(prior.join("SKILL.md")).unwrap(), original);
    assert!(ops::get_state(&env).unwrap().packages.is_empty());
}

#[test]
fn snapshot_collision_self_registration_does_not_replace_an_unknown_manifest() {
    let (_tmp, env) = make_env();
    fs::create_dir_all(env.real_home.join(".codex")).unwrap();
    let prior = env.paths.store_dir().join("icydog");
    write_mcp(&prior, "other");
    let original = fs::read(prior.join("mcp.toml")).unwrap();
    let command = env.home.join("icydog-desktop.exe");
    assert!(ops::bind_self_mcp(&env, &command, "codex").is_err());
    assert_eq!(fs::read(prior.join("mcp.toml")).unwrap(), original);
    assert!(!env.home.join(".codex/config.toml").exists());
}

#[test]
fn snapshot_collision_preserves_case_alias_on_insensitive_volumes() {
    let (tmp, env) = make_env();
    let src = tmp.path().join("Demo");
    write_skill(&src, "original");
    ops::import_package(&env, &src.to_string_lossy(), None, None).unwrap();
    let alias = env.paths.store_dir().join("demo/SKILL.md");
    if !alias.exists() {
        return;
    }
    let original = fs::read(&alias).unwrap();
    write_skill(&src, "replacement");
    assert!(ops::import_package(&env, &src.to_string_lossy(), Some("demo".into()), None).is_err());
    assert_eq!(fs::read(alias).unwrap(), original);
    assert_eq!(ops::get_state(&env).unwrap().packages.len(), 1);
}

#[test]
fn doctor_ignores_intentionally_disabled_last_binding() {
    let (tmp, env) = make_env();
    fs::create_dir_all(env.real_home.join(".claude")).unwrap();
    let src = tmp.path().join("demo");
    write_mcp(&src, "demo");
    ops::import_package(&env, &src.to_string_lossy(), None, None).unwrap();
    ops::bind_agent_config(&env, "claude-code:global", "demo").unwrap();
    let graph = ops::set_config_enabled(&env, "demo", false).unwrap();
    assert!(graph.apply_errors.is_empty());
    assert_eq!(graph.agents[0].status, "empty");
    assert!(ops::doctor(&env, false).unwrap().diagnostics.is_empty());
}

#[test]
fn apply_leaves_unchanged_mcp_config_untouched() {
    let (tmp, env) = make_env();
    let mcp_src = tmp.path().join("src-mcp");
    write_mcp(&mcp_src, "demo-mcp");
    ops::import_package(
        &env,
        &mcp_src.to_string_lossy(),
        Some("demo-mcp".to_string()),
        None,
    )
    .unwrap();
    let project = tmp.path().join("project");
    fs::create_dir_all(&project).unwrap();
    mark_project_used(&env, &project, &["claude-code", "kimi-code"]);
    ops::add_project_agent(&env, &project.to_string_lossy()).unwrap();
    let agent_id = format!(
        "{}:project:{}",
        icydog_core::adapters::CLIENT_ALL,
        icydog_core::store::path_string(&project.canonicalize().unwrap())
    );
    ops::bind_agent_config(&env, &agent_id, "demo-mcp").unwrap();

    let mcp_file = project.join(".mcp.json");
    let compact = r#"{"mcpServers":{"other":{"url":"https://example.com"},"icydog-demo-mcp":{"command":"echo","args":["hello"]}}}"#;
    fs::write(&mcp_file, compact).unwrap();

    let report = ops::apply_all(&env).unwrap();
    assert!(report.errors.is_empty());
    assert!(report.changed.is_empty());
    assert_eq!(fs::read_to_string(&mcp_file).unwrap(), compact);
}

#[test]
fn invalid_mcp_servers_type_reports_conflict() {
    let (tmp, env) = make_env();
    let mcp_src = tmp.path().join("src-mcp");
    write_mcp(&mcp_src, "demo-mcp");
    ops::import_package(
        &env,
        &mcp_src.to_string_lossy(),
        Some("demo-mcp".to_string()),
        None,
    )
    .unwrap();
    let project = tmp.path().join("project");
    fs::create_dir_all(&project).unwrap();
    mark_project_used(&env, &project, &["claude-code", "kimi-code"]);
    ops::add_project_agent(&env, &project.to_string_lossy()).unwrap();
    let agent_id = format!(
        "{}:project:{}",
        icydog_core::adapters::CLIENT_ALL,
        icydog_core::store::path_string(&project.canonicalize().unwrap())
    );
    ops::bind_agent_config(&env, &agent_id, "demo-mcp").unwrap();

    fs::write(project.join(".mcp.json"), "{ \"mcpServers\": [] }").unwrap();
    let graph = ops::get_graph(&env).unwrap();
    let agent = graph
        .agents
        .iter()
        .find(|a| a.id == format!("agent:{agent_id}"))
        .unwrap();
    assert_eq!(agent.status, "conflict");
    assert!(agent
        .message
        .as_deref()
        .unwrap_or_default()
        .contains("mcpServers must be an object"));

    let report = ops::apply_all(&env).unwrap();
    assert_eq!(report.errors.len(), 1);
    assert_eq!(
        fs::read_to_string(project.join(".mcp.json")).unwrap(),
        "{ \"mcpServers\": [] }"
    );
}

#[test]
fn rejects_future_schema_version() {
    let (_tmp, env) = make_env();
    fs::create_dir_all(env.paths.root.as_path()).unwrap();
    fs::write(env.paths.state_file(), "schema_version = 99\n").unwrap();
    let err = ops::get_graph(&env).unwrap_err().to_string();
    assert!(err.contains("unsupported state schema version"));
}

#[test]
fn rejects_drive_paths_and_reserved_names() {
    use icydog_core::store::{parse_source, validate_package_name};

    assert!(parse_source("D:/definitely-missing-icydog-dir", None).is_err());
    assert!(parse_source("owner/repo", None).is_ok());
    assert!(validate_package_name("CON").is_err());
    assert!(validate_package_name("com1.txt").is_err());
    assert!(validate_package_name("console").is_ok());
}

#[test]
fn connect_config_to_project_uses_single_project_agent() {
    let (tmp, env) = make_env();
    let skill_src = tmp.path().join("src-skill");
    write_skill(&skill_src, "demo");
    ops::import_package(
        &env,
        &skill_src.to_string_lossy(),
        Some("demo".to_string()),
        None,
    )
    .unwrap();
    ops::create_config(&env, "demo-default", "demo").unwrap();

    let project = tmp.path().join("project");
    fs::create_dir_all(&project).unwrap();
    mark_project_used(&env, &project, &["claude-code", "kimi-code"]);
    let snapshot =
        ops::connect_config_to_project(&env, "demo-default", &project.to_string_lossy()).unwrap();
    let target = icydog_core::store::path_string(&project.canonicalize().unwrap());
    assert_eq!(
        snapshot
            .agents
            .iter()
            .filter(|a| a.id.contains(":project:"))
            .count(),
        1
    );
    let agent = snapshot
        .agents
        .iter()
        .find(|a| a.id.contains(":project:"))
        .unwrap();
    assert_eq!(agent.id, format!("agent:*:project:{target}"));
    assert_eq!(agent.client, "*");
    assert_eq!(agent.scope, icydog_core::model::AgentScope::Project);
    assert_eq!(agent.configs, vec!["demo-default".to_string()]);
    assert_eq!(agent.status, "ok");
    assert!(project.join(".claude").join("skills").join("demo").exists());
    assert!(project.join(".kimi-code").join("skills").join("demo").exists());
    assert!(!project.join(".icydog").exists());

    // Connecting the same config to the same project again is a no-op.
    let snapshot =
        ops::connect_config_to_project(&env, "demo-default", &project.to_string_lossy()).unwrap();
    assert_eq!(
        snapshot
            .agents
            .iter()
            .filter(|a| a.id.contains(":project:"))
            .count(),
        1
    );
    assert_eq!(
        snapshot
            .agents
            .iter()
            .find(|a| a.id.contains(":project:"))
            .unwrap()
            .configs,
        vec!["demo-default".to_string()]
    );

    // A second config of the same package cannot be connected to the same project.
    ops::create_config(&env, "demo-second", "demo").unwrap();
    assert!(
        ops::connect_config_to_project(&env, "demo-second", &project.to_string_lossy()).is_err()
    );
    let graph = ops::get_graph(&env).unwrap();
    assert_eq!(
        graph
            .agents
            .iter()
            .filter(|a| a.id.contains(":project:"))
            .count(),
        1
    );
    assert_eq!(
        graph
            .agents
            .iter()
            .find(|a| a.id.contains(":project:"))
            .unwrap()
            .configs,
        vec!["demo-default".to_string()]
    );

    // Missing project directory fails without creating an agent.
    let missing = tmp.path().join("missing");
    assert!(
        ops::connect_config_to_project(&env, "demo-second", &missing.to_string_lossy()).is_err()
    );
    assert_eq!(
        ops::get_graph(&env)
            .unwrap()
            .agents
            .iter()
            .filter(|a| a.id.contains(":project:"))
            .count(),
        1
    );

    // An existing project agent is reused rather than duplicated.
    let project2 = tmp.path().join("project2");
    fs::create_dir_all(&project2).unwrap();
    mark_project_used(&env, &project2, &["claude-code", "kimi-code"]);
    ops::add_project_agent(&env, &project2.to_string_lossy()).unwrap();
    let snapshot =
        ops::connect_config_to_project(&env, "demo-default", &project2.to_string_lossy()).unwrap();
    let target2 = icydog_core::store::path_string(&project2.canonicalize().unwrap());
    assert_eq!(
        snapshot
            .agents
            .iter()
            .filter(|a| a.id.contains(":project:"))
            .count(),
        2
    );
    let reused = snapshot
        .agents
        .iter()
        .find(|a| a.id == format!("agent:*:project:{target2}"))
        .unwrap();
    assert_eq!(reused.configs, vec!["demo-default".to_string()]);
    assert!(project2.join(".kimi-code").join("skills").join("demo").exists());
    assert!(project2.join(".claude").join("skills").join("demo").exists());
}

#[test]
fn migrates_per_client_project_agents_to_single_project_agent() {
    let (tmp, env) = make_env();
    let skill_src = tmp.path().join("src-skill");
    write_skill(&skill_src, "demo");
    ops::import_package(
        &env,
        &skill_src.to_string_lossy(),
        Some("demo".to_string()),
        None,
    )
    .unwrap();
    ops::create_config(&env, "demo-default", "demo").unwrap();
    let project = tmp.path().join("project");
    fs::create_dir_all(&project).unwrap();
    mark_project_used(&env, &project, &["claude-code", "kimi-code"]);
    let target = icydog_core::store::path_string(&project.canonicalize().unwrap());
    fs::create_dir_all(env.paths.root.as_path()).unwrap();
    let legacy = format!(
        r#"
schema_version = 2

[packages.demo]
kind = "skill"
digest = "sha256:legacy"

[packages.demo.source]
type = "local"
path = "D:\\src\\demo"

[configs.demo-default]
package = "demo"
enabled = true

[agents.'claude-code:project:{target}']
client = "claude-code"
scope = "project"
target = "{target_escaped}"
configs = ["demo-default"]

[agents.'kimi-code:project:{target}']
client = "kimi-code"
scope = "project"
target = "{target_escaped}"
configs = ["demo-default"]
"#,
        target_escaped = target.replace('\\', "\\\\"),
    );
    fs::write(env.paths.state_file(), legacy).unwrap();

    let graph = ops::get_graph(&env).unwrap();
    assert_eq!(
        graph
            .agents
            .iter()
            .filter(|a| a.id.contains(":project:"))
            .count(),
        1
    );
    let agent = graph
        .agents
        .iter()
        .find(|a| a.id == format!("agent:*:project:{target}"))
        .unwrap();
    assert_eq!(agent.configs, vec!["demo-default".to_string()]);

    let report = ops::apply_all(&env).unwrap();
    assert!(report.errors.is_empty());
    assert!(project.join(".claude").join("skills").join("demo").exists());
    assert!(project.join(".kimi-code").join("skills").join("demo").exists());
    let graph = ops::get_graph(&env).unwrap();
    let agent = graph
        .agents
        .iter()
        .find(|a| a.id == format!("agent:*:project:{target}"))
        .unwrap();
    assert_eq!(agent.status, "ok");

    let saved = fs::read_to_string(env.paths.state_file()).unwrap();
    assert!(saved.contains(&format!("schema_version = {}", icydog_core::model::SCHEMA_VERSION)));
    assert!(!saved.contains("claude-code:project"));
    assert!(!saved.contains("kimi-code:project"));
}

#[test]
fn project_agent_cleanup_removes_links() {
    let (tmp, env) = make_env();
    let skill_src = tmp.path().join("src-skill");
    write_skill(&skill_src, "demo");
    ops::import_package(
        &env,
        &skill_src.to_string_lossy(),
        Some("demo".to_string()),
        None,
    )
    .unwrap();
    ops::create_config(&env, "cfg", "demo").unwrap();
    let project = tmp.path().join("project");
    fs::create_dir_all(&project).unwrap();
    mark_project_used(&env, &project, &["claude-code", "kimi-code"]);
    let snapshot =
        ops::connect_config_to_project(&env, "cfg", &project.to_string_lossy()).unwrap();
    let agent_id = snapshot.agents[0]
        .id
        .strip_prefix("agent:")
        .unwrap()
        .to_string();

    assert!(project
        .join(".claude")
        .join("skills")
        .join("demo")
        .join("SKILL.md")
        .is_file());

    // Disabling removes every managed link.
    ops::set_config_enabled(&env, "cfg", false).unwrap();
    assert!(!project.join(".claude").join("skills").join("demo").exists());
    assert!(!project.join(".kimi-code").join("skills").join("demo").exists());

    // Re-enabling restores the links.
    ops::set_config_enabled(&env, "cfg", true).unwrap();
    assert!(project.join(".claude").join("skills").join("demo").exists());
    assert!(project.join(".kimi-code").join("skills").join("demo").exists());

    // Deleting the agent cleans native links.
    ops::delete_agent(&env, &agent_id).unwrap();
    assert!(!project.join(".claude").join("skills").join("demo").exists());
    assert!(!project.join(".kimi-code").join("skills").join("demo").exists());
}

#[test]
fn project_waits_for_a_client_then_applies_after_opening() {
    let (tmp, env) = make_env();
    let src = tmp.path().join("demo-mcp");
    write_mcp(&src, "demo-mcp");
    ops::import_package(&env, &src.to_string_lossy(), Some("demo-mcp".into()), None).unwrap();
    let project = tmp.path().join("project");
    fs::create_dir_all(&project).unwrap();
    let graph =
        ops::connect_config_to_project(&env, "demo-mcp", &project.to_string_lossy()).unwrap();
    let node = graph
        .agents
        .iter()
        .find(|a| a.id.contains(":project:"))
        .unwrap();
    assert_eq!(node.status, "pending");
    assert!(node.message.is_some());
    assert_eq!(node.configs, ["demo-mcp"]);
    assert_eq!(fs::read_dir(&project).unwrap().count(), 0);

    mark_project_used(&env, &project, &["claude-code"]);
    let report = ops::apply_all(&env).unwrap();
    assert!(report.errors.is_empty(), "{:?}", report.errors);
    assert!(project.join(".mcp.json").is_file());
    let updated = ops::get_graph(&env).unwrap();
    let applied = updated.agents.iter().find(|a| a.id == node.id).unwrap();
    assert_eq!(applied.status, "ok");
    assert_eq!(
        serde_json::to_value(applied).unwrap()["projectClients"],
        serde_json::json!(["Claude Code"])
    );
}

#[test]
fn project_codex_requires_user_trust_and_preserves_manual_config() {
    let (tmp, env) = make_env();
    let src = tmp.path().join("demo-mcp");
    write_mcp(&src, "demo-mcp");
    ops::import_package(&env, &src.to_string_lossy(), Some("demo-mcp".into()), None).unwrap();
    let skill = tmp.path().join("demo");
    write_skill(&skill, "demo");
    ops::import_package(&env, &skill.to_string_lossy(), Some("demo".into()), None).unwrap();
    ops::create_config(&env, "demo-skill", "demo").unwrap();
    let project = tmp.path().join("test 项目");
    fs::create_dir_all(project.join(".codex")).unwrap();
    let local = project.join(".codex/config.toml");
    let trust = |dir: &std::path::Path, level: &str| {
        let key = icydog_core::store::path_string(&dir.canonicalize().unwrap());
        format!(
            "[projects.{}]\ntrust_level = \"{level}\"\n",
            serde_json::to_string(&key).unwrap()
        )
    };
    let manual = format!(
        "# keep\n[mcp_servers.manual]\ncommand = \"mine\"\n{}",
        trust(&project, "trusted")
    );
    fs::write(&local, &manual).unwrap();
    fs::create_dir_all(env.real_home.join(".codex")).unwrap();
    let profile = env.real_home.join(".codex/config.toml");
    fs::write(
        &profile,
        trust(tmp.path(), "trusted") + &trust(&project, "untrusted"),
    )
    .unwrap();
    let graph =
        ops::connect_config_to_project(&env, "demo-mcp", &project.to_string_lossy()).unwrap();
    let node = graph
        .agents
        .iter()
        .find(|a| a.id.contains(":project:"))
        .unwrap();
    let id = node.id.strip_prefix("agent:").unwrap();
    ops::bind_agent_config(&env, id, "demo-skill").unwrap();
    assert!(!project.join(".agents").exists());
    assert_eq!(fs::read_to_string(&local).unwrap(), manual);

    let trusted = format!("\u{feff}{}", trust(&project, "trusted"));
    fs::write(&profile, &trusted).unwrap();
    let report = ops::apply_all(&env).unwrap();
    assert!(report.errors.is_empty(), "{:?}", report.errors);
    let link = project.join(".agents/skills/demo");
    assert!(link.join("SKILL.md").is_file());
    assert!(!project.join(".kimi-code").exists());
    assert!(!project.join(".mcp.json").exists());
    assert!(!project.join(".claude").exists());
    let text = fs::read_to_string(&local).unwrap();
    let doc: toml::Value = toml::from_str(&text).unwrap();
    assert_eq!(
        doc["mcp_servers"]["icydog-demo-mcp"]["command"].as_str(),
        Some("echo")
    );
    assert_eq!(
        doc["mcp_servers"]["manual"]["command"].as_str(),
        Some("mine")
    );
    assert!(text.contains("# keep"));
    let updated = ops::get_graph(&env).unwrap();
    let applied = updated.agents.iter().find(|a| a.id == node.id).unwrap();
    assert_eq!(applied.status, "ok", "{:?}", applied.message);
    assert_eq!(
        serde_json::to_value(applied).unwrap()["projectClients"],
        serde_json::json!(["Codex"])
    );
    assert!(ops::apply_all(&env).unwrap().changed.is_empty());
    ops::unbind_agent_config(&env, id, "demo-mcp").unwrap();
    ops::unbind_agent_config(&env, id, "demo-skill").unwrap();
    assert!(!link.exists());
    let remaining = fs::read_to_string(&local).unwrap();
    assert!(remaining.contains("# keep") && remaining.contains("manual"));
    assert!(!remaining.contains("icydog-demo-mcp"));
    assert_eq!(fs::read_to_string(&profile).unwrap(), trusted);
}

#[test]
fn project_codex_handles_self_mcp_alias_and_independent_registry_errors() {
    let (tmp, env) = make_env();
    let project = tmp.path().join("repo");
    fs::create_dir_all(project.join("nested")).unwrap();
    let alias = project.join("nested").join("..");
    let key = serde_json::to_string(&icydog_core::store::path_string(&alias)).unwrap();
    let profile = env.real_home.join(".codex/config.toml");
    fs::create_dir_all(profile.parent().unwrap()).unwrap();
    let trust = format!("[projects.{key}]\ntrust_level = \"trusted\"\n");
    fs::write(&profile, &trust).unwrap();
    let command = tmp.path().join("icydog-desktop.exe");
    ops::register_self_mcp(&env, &command);
    let user_config = env.home.join(".codex/config.toml");
    let global = fs::read(&user_config).unwrap();
    let kimi = env.real_home.join(".kimi-code/session_index.jsonl");
    fs::create_dir_all(kimi.parent().unwrap()).unwrap();
    fs::write(&kimi, "{invalid").unwrap();
    let graph = ops::connect_config_to_project(&env, "icydog", &project.to_string_lossy()).unwrap();
    let node = graph
        .agents
        .iter()
        .find(|a| a.id.contains(":project:"))
        .unwrap();
    let id = node.id.strip_prefix("agent:").unwrap();
    assert_eq!(node.status, "conflict");
    assert_eq!(node.project_clients, ["Codex"]);
    assert!(
        graph
            .apply_errors
            .iter()
            .any(|err| err.contains("Kimi Code"))
    );
    let local = project.join(".codex/config.toml");
    let config = fs::read_to_string(&local).unwrap();
    let doc: toml::Value = toml::from_str(&config).unwrap();
    assert_eq!(
        doc["mcp_servers"]["icydog"]["args"][0].as_str(),
        Some("mcp")
    );

    fs::write(&kimi, "").unwrap();
    fs::write(&profile, format!("[projects.{key}]\ntrust_level = true\n")).unwrap();
    let report = ops::apply_agent_by_id(&env, id).unwrap();
    assert!(report.errors.iter().any(|err| err.contains("Codex")));
    assert_eq!(fs::read_to_string(&local).unwrap(), config);
    fs::write(&profile, &trust).unwrap();
    let report = ops::apply_agent_by_id(&env, id).unwrap();
    assert!(report.errors.is_empty() && report.changed.is_empty());
    ops::unbind_agent_config(&env, id, "icydog").unwrap();
    assert!(
        !fs::read_to_string(&local)
            .unwrap_or_default()
            .contains("icydog")
    );
    assert_eq!(fs::read(&user_config).unwrap(), global);
    assert_eq!(fs::read_to_string(&profile).unwrap(), trust);
}

#[test]
fn project_codex_never_cleans_the_user_profile_as_a_project() {
    let (tmp, env) = make_env();
    let profile = env.real_home.join(".codex/config.toml");
    fs::create_dir_all(profile.parent().unwrap()).unwrap();
    let manual = "[mcp_servers.icydog-global]\ncommand = \"keep\"\n";
    fs::write(&profile, manual).unwrap();
    let src = tmp.path().join("demo-mcp");
    write_mcp(&src, "demo-mcp");
    ops::import_package(&env, &src.to_string_lossy(), Some("demo-mcp".into()), None).unwrap();
    let graph =
        ops::connect_config_to_project(&env, "demo-mcp", &env.real_home.to_string_lossy()).unwrap();
    let node = graph
        .agents
        .iter()
        .find(|a| a.id.contains(":project:"))
        .unwrap();
    assert_eq!(node.status, "pending");
    ops::delete_agent(&env, node.id.strip_prefix("agent:").unwrap()).unwrap();
    assert_eq!(fs::read_to_string(&profile).unwrap(), manual);
}

#[test]
fn project_registry_parse_failure_preserves_previous_binding() {
    let (tmp, env) = make_env();
    let src = tmp.path().join("demo-mcp");
    write_mcp(&src, "demo-mcp");
    ops::import_package(&env, &src.to_string_lossy(), Some("demo-mcp".into()), None).unwrap();
    let project = tmp.path().join("project");
    fs::create_dir_all(&project).unwrap();
    mark_project_used(&env, &project, &["claude-code"]);
    ops::connect_config_to_project(&env, "demo-mcp", &project.to_string_lossy()).unwrap();
    let before = fs::read(project.join(".mcp.json")).unwrap();
    fs::write(env.real_home.join(".claude.json"), "{bad").unwrap();
    let report = ops::apply_all(&env).unwrap();
    assert!(!report.errors.is_empty());
    assert_eq!(fs::read(project.join(".mcp.json")).unwrap(), before);
}

#[test]
fn project_agent_only_writes_clients_that_opened_the_project() {
    let (tmp, env) = make_env();
    let skill_src = tmp.path().join("src-skill");
    write_skill(&skill_src, "demo");
    let mcp_src = tmp.path().join("src-mcp");
    write_mcp(&mcp_src, "demo-mcp");
    ops::import_package(
        &env,
        &skill_src.to_string_lossy(),
        Some("demo".to_string()),
        None,
    )
    .unwrap();
    ops::import_package(
        &env,
        &mcp_src.to_string_lossy(),
        Some("demo-mcp".to_string()),
        None,
    )
    .unwrap();
    ops::create_config(&env, "demo-skill", "demo").unwrap();

    let project = tmp.path().join("project");
    fs::create_dir_all(&project).unwrap();
    mark_project_used(&env, &project, &["kimi-code"]);
    let snapshot =
        ops::connect_config_to_project(&env, "demo-skill", &project.to_string_lossy()).unwrap();
    let agent_id = snapshot
        .agents
        .iter()
        .find(|a| a.id.contains(":project:"))
        .unwrap()
        .id
        .strip_prefix("agent:")
        .unwrap()
        .to_string();
    ops::bind_agent_config(&env, &agent_id, "demo-mcp").unwrap();

    assert!(project.join(".kimi-code").join("skills").join("demo").join("SKILL.md").is_file());
    assert!(project.join(".kimi-code").join("mcp.json").is_file());
    assert!(!project.join(".claude").exists());
    assert!(!project.join(".mcp.json").exists());
    let graph = ops::get_graph(&env).unwrap();
    let agent = graph
        .agents
        .iter()
        .find(|a| a.id == format!("agent:{agent_id}"))
        .unwrap();
    assert_eq!(agent.status, "ok", "{:?}", agent.message);

    // Leftover artifacts for an inactive client are reported and cleaned.
    fs::create_dir_all(project.join(".claude").join("skills")).unwrap();
    fs::write(
        project.join(".mcp.json"),
        r#"{"mcpServers":{"icydog-demo-mcp":{"command":"echo","args":["hello"]}}}"#,
    )
    .unwrap();
    let graph = ops::get_graph(&env).unwrap();
    let agent = graph
        .agents
        .iter()
        .find(|a| a.id == format!("agent:{agent_id}"))
        .unwrap();
    assert_eq!(agent.status, "drifted");
    let report = ops::apply_all(&env).unwrap();
    assert!(report.errors.is_empty(), "{:?}", report.errors);
    assert!(!project.join(".mcp.json").exists());
    assert!(!project.join(".claude").exists());
    assert!(project.join(".kimi-code").join("mcp.json").is_file());

    // A Claude-only project writes only Claude's files.
    let project2 = tmp.path().join("project-claude");
    fs::create_dir_all(&project2).unwrap();
    mark_project_used(&env, &project2, &["claude-code"]);
    ops::connect_config_to_project(&env, "demo-skill", &project2.to_string_lossy()).unwrap();
    assert!(project2
        .join(".claude")
        .join("skills")
        .join("demo")
        .join("SKILL.md")
        .is_file());
    assert!(!project2.join(".kimi-code").exists());
}

#[test]
fn refresh_adopts_same_mcp_for_both_clients() {
    let (_tmp, env) = make_env();
    fs::create_dir_all(env.real_home.join(".claude")).unwrap();
    fs::create_dir_all(env.real_home.join(".kimi-code")).unwrap();
    fs::create_dir_all(env.home.join(".kimi-code")).unwrap();
    let entry = r#"{"command":"npx","args":["-y","tavily-mcp"]}"#;
    let claude_json = env.home.join(".claude.json");
    let kimi_json = env.home.join(".kimi-code").join("mcp.json");
    fs::write(&claude_json, format!(r#"{{"mcpServers":{{"tavily":{entry}}}}}"#)).unwrap();
    fs::write(&kimi_json, format!(r#"{{"mcpServers":{{"tavily":{entry}}}}}"#)).unwrap();

    let graph = ops::refresh_agents_with(&env, &offline).unwrap();
    assert_eq!(graph.packages.len(), 1);
    assert_eq!(graph.configs.len(), 1);
    assert_eq!(graph.configs[0].name, "tavily");
    for id in ["agent:claude-code:global", "agent:kimi-code:global"] {
        let agent = graph.agents.iter().find(|a| a.id == id).unwrap();
        assert_eq!(agent.configs, vec!["tavily"]);
        assert_eq!(agent.status, "ok");
    }
    for path in [&claude_json, &kimi_json] {
        let doc: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap();
        assert!(doc["mcpServers"].get("tavily").is_none());
        assert_eq!(doc["mcpServers"]["icydog-tavily"]["command"], "npx");
    }
}

#[test]
fn refresh_leaves_differing_mcp_entry_unmanaged() {
    let (_tmp, env) = make_env();
    fs::create_dir_all(env.real_home.join(".claude")).unwrap();
    fs::create_dir_all(env.real_home.join(".kimi-code")).unwrap();
    fs::create_dir_all(env.home.join(".kimi-code")).unwrap();
    let claude_json = env.home.join(".claude.json");
    let kimi_json = env.home.join(".kimi-code").join("mcp.json");
    fs::write(
        &claude_json,
        r#"{"mcpServers":{"tavily":{"command":"npx","args":["-y","tavily-mcp"]}}}"#,
    )
    .unwrap();
    fs::write(
        &kimi_json,
        r#"{"mcpServers":{"tavily":{"command":"uvx","args":["other"]}}}"#,
    )
    .unwrap();

    // Kimi is scanned first, so it owns the package; Claude's differing entry
    // is left untouched.
    let graph = ops::refresh_agents_with(&env, &offline).unwrap();
    assert_eq!(graph.packages.len(), 1);
    let claude = graph
        .agents
        .iter()
        .find(|a| a.id == "agent:claude-code:global")
        .unwrap();
    assert!(claude.configs.is_empty());
    let doc: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&claude_json).unwrap()).unwrap();
    assert_eq!(doc["mcpServers"]["tavily"]["command"], "npx");
    let kimi_doc: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&kimi_json).unwrap()).unwrap();
    assert_eq!(kimi_doc["mcpServers"]["icydog-tavily"]["command"], "uvx");
}

#[test]
fn reports_apply_errors_when_agent_config_is_unwritable() {
    let (tmp, env) = make_env();
    fs::create_dir_all(env.real_home.join(".claude")).unwrap();
    let mcp_src = tmp.path().join("src-mcp");
    write_mcp(&mcp_src, "demo-mcp");
    let imported = ops::import_package(
        &env,
        &mcp_src.to_string_lossy(),
        Some("demo-mcp".to_string()),
        None,
    )
    .unwrap();
    assert!(imported.snapshot.apply_errors.is_empty());

    fs::write(env.home.join(".claude.json"), "not json").unwrap();
    let graph = ops::bind_agent_config(&env, "claude-code:global", "demo-mcp").unwrap();
    assert_eq!(graph.apply_errors.len(), 1);
    assert!(graph.apply_errors[0].contains("claude-code:global"));
    let agent = graph
        .agents
        .iter()
        .find(|a| a.id == "agent:claude-code:global")
        .unwrap();
    assert_eq!(agent.status, "conflict");

    // A later successful write clears the stale apply errors.
    fs::write(env.home.join(".claude.json"), "{}").unwrap();
    let graph = ops::set_config_enabled(&env, "demo-mcp", true).unwrap();
    assert!(graph.apply_errors.is_empty());
}

#[test]
fn apply_skips_missing_project_directory() {
    let (tmp, env) = make_env();
    let mcp_src = tmp.path().join("src-mcp");
    write_mcp(&mcp_src, "demo-mcp");
    ops::import_package(
        &env,
        &mcp_src.to_string_lossy(),
        Some("demo-mcp".to_string()),
        None,
    )
    .unwrap();
    let project = tmp.path().join("project");
    fs::create_dir_all(&project).unwrap();
    mark_project_used(&env, &project, &["claude-code", "kimi-code"]);
    ops::connect_config_to_project(&env, "demo-mcp", &project.to_string_lossy()).unwrap();
    assert!(project.join(".mcp.json").is_file());

    fs::remove_dir_all(&project).unwrap();
    let graph = ops::set_config_enabled(&env, "demo-mcp", true).unwrap();
    assert!(graph.apply_errors.is_empty(), "{:?}", graph.apply_errors);
    assert!(!project.exists());
    let agent = graph
        .agents
        .iter()
        .find(|a| a.id.contains(":project:"))
        .unwrap();
    assert_eq!(agent.status, "missing");
    assert!(agent.message.as_deref().unwrap_or("").contains("项目目录不存在"));
}

#[test]
fn resolves_agent_write_dirs() {
    let (tmp, env) = make_env();
    fs::create_dir_all(env.real_home.join(".claude")).unwrap();
    fs::create_dir_all(env.real_home.join(".kimi-code")).unwrap();
    let project = tmp.path().join("project");
    fs::create_dir_all(&project).unwrap();
    let graph = ops::add_project_agent(&env, &project.to_string_lossy()).unwrap();
    let project_agent_id = graph
        .agents
        .iter()
        .find(|a| a.id.contains(":project:"))
        .unwrap()
        .id
        .strip_prefix("agent:")
        .unwrap()
        .to_string();
    assert_eq!(
        ops::agent_write_dir(&env, &project_agent_id).unwrap(),
        icydog_core::store::path_string(&project.canonicalize().unwrap())
    );
    assert_eq!(
        ops::agent_write_dir(&env, "claude-code:global").unwrap(),
        icydog_core::store::path_string(&env.home.join(".claude"))
    );
    assert_eq!(
        ops::agent_write_dir(&env, "kimi-code:global").unwrap(),
        icydog_core::store::path_string(&env.home.join(".kimi-code"))
    );
    let claude_node = graph
        .agents
        .iter()
        .find(|a| a.id == "agent:claude-code:global")
        .unwrap();
    assert_eq!(
        claude_node.write_target.as_deref(),
        Some(icydog_core::store::path_string(&env.home.join(".claude")).as_str())
    );
    let project_node = graph
        .agents
        .iter()
        .find(|a| a.id == format!("agent:{project_agent_id}"))
        .unwrap();
    assert_eq!(
        project_node.write_target.as_deref(),
        Some(icydog_core::store::path_string(&project.canonicalize().unwrap()).as_str())
    );
    assert!(ops::agent_write_dir(&env, "missing:global").is_err());

    // A deleted project directory errors instead of being recreated.
    fs::remove_dir_all(&project).unwrap();
    assert!(ops::agent_write_dir(&env, &project_agent_id).is_err());
}

#[test]
fn supports_all_cc_switch_clients_for_skills_and_mcp() {
    let (tmp, env) = make_env();
    for dir in [
        ".claude",
        ".kimi-code",
        ".codex",
        ".gemini",
        ".grok",
        ".config/opencode",
        ".hermes",
        ".pi/agent",
        ".minimax",
        ".dsh",
        ".omp/agent",
        ".zcode",
    ] {
        fs::create_dir_all(env.real_home.join(dir)).unwrap();
    }
    fs::create_dir_all(env.real_home.join(".gemini").join("config")).unwrap();
    fs::write(env.real_home.join(".gemini").join("settings.json"), "{}").unwrap();

    let codex_config = env.home.join(".codex").join("config.toml");
    fs::create_dir_all(codex_config.parent().unwrap()).unwrap();
    fs::write(&codex_config, "model = \"gpt-5\" # keep\n").unwrap();
    let hermes_config = env.home.join(".hermes").join("config.yaml");
    fs::create_dir_all(hermes_config.parent().unwrap()).unwrap();
    fs::write(&hermes_config, "model: x # keep\n").unwrap();

    let skill_src = tmp.path().join("src-skill");
    write_skill(&skill_src, "demo");
    let mcp_src = tmp.path().join("src-mcp");
    write_mcp(&mcp_src, "demo-mcp");
    let web_src = tmp.path().join("src-web");
    fs::create_dir_all(&web_src).unwrap();
    fs::write(
        &web_src.join("mcp.toml"),
        "name = \"web-mcp\"\nurl = \"https://example.com/mcp\"\nheaders = { X-Token = \"abc\" }\n",
    )
    .unwrap();
    ops::import_package(&env, &skill_src.to_string_lossy(), Some("demo".to_string()), None).unwrap();
    ops::import_package(&env, &mcp_src.to_string_lossy(), Some("demo-mcp".to_string()), None).unwrap();
    ops::import_package(&env, &web_src.to_string_lossy(), Some("web-mcp".to_string()), None).unwrap();
    ops::create_config(&env, "demo-skill", "demo").unwrap();

    let clients = icydog_core::adapters::supported_clients();
    assert_eq!(clients.len(), 13);
    let mut graph = ops::get_graph(&env).unwrap();
    for client in clients {
        assert!(
            graph.agents.iter().any(|a| a.id == format!("agent:{client}:global")),
            "missing detected agent for {client}"
        );
    }
    for client in clients {
        let agent_id = format!("{client}:global");
        for cfg in ["demo-skill", "demo-mcp", "web-mcp"] {
            graph = ops::bind_agent_config(&env, &agent_id, cfg).unwrap();
            assert!(graph.apply_errors.is_empty(), "{client}: {:?}", graph.apply_errors);
        }
    }
    for client in clients {
        let agent = graph
            .agents
            .iter()
            .find(|a| a.id == format!("agent:{client}:global"))
            .unwrap();
        assert_eq!(agent.status, "ok", "{client}: {:?}", agent.message);
        assert_eq!(agent.configs.len(), 3);
    }

    let skill_dirs = [
        ("claude-code", env.home.join(".claude").join("skills")),
        ("kimi-code", env.home.join(".kimi-code").join("skills")),
        ("codex", env.home.join(".codex").join("skills")),
        ("gemini-cli", env.home.join(".gemini").join("skills")),
        ("grok-build", env.home.join(".grok").join("skills")),
        ("opencode", env.home.join(".config").join("opencode").join("skills")),
        ("hermes", env.home.join(".hermes").join("skills")),
        ("pi", env.home.join(".pi").join("agent").join("skills")),
        ("minimax-code", env.home.join(".minimax").join("skills")),
        ("deepseek-harness", env.home.join(".dsh").join("skills")),
        ("antigravity", env.home.join(".gemini").join("config").join("skills")),
        ("oh-my-pi", env.home.join(".omp").join("agent").join("skills")),
        ("zcode", env.home.join(".zcode").join("skills")),
    ];
    for (client, dir) in &skill_dirs {
        assert!(dir.join("demo").join("SKILL.md").is_file(), "missing skill link for {client}");
    }

    // Codex / Grok Build: TOML [mcp_servers], headers vs http_headers.
    let codex_text = fs::read_to_string(&codex_config).unwrap();
    assert!(codex_text.contains("# keep"), "{codex_text}");
    let codex: toml::Value = toml::from_str(&codex_text).unwrap();
    assert_eq!(codex["model"].as_str(), Some("gpt-5"));
    let entry = &codex["mcp_servers"]["icydog-demo-mcp"];
    assert_eq!(entry["command"].as_str(), Some("echo"));
    assert!(entry.get("type").is_none());
    let web = &codex["mcp_servers"]["icydog-web-mcp"];
    assert_eq!(web["url"].as_str(), Some("https://example.com/mcp"));
    assert_eq!(web["http_headers"]["X-Token"].as_str(), Some("abc"));
    assert!(web.get("headers").is_none());
    let grok: toml::Value = toml::from_str(
        &fs::read_to_string(env.home.join(".grok").join("config.toml")).unwrap(),
    )
    .unwrap();
    assert_eq!(grok["mcp_servers"]["icydog-web-mcp"]["headers"]["X-Token"].as_str(), Some("abc"));
    assert_eq!(grok["mcp_servers"]["icydog-demo-mcp"]["command"].as_str(), Some("echo"));

    // Gemini CLI: httpUrl for HTTP servers, no type field.
    let gemini: serde_json::Value = serde_json::from_str(
        &fs::read_to_string(env.home.join(".gemini").join("settings.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(gemini["mcpServers"]["icydog-demo-mcp"]["command"], "echo");
    assert!(gemini["mcpServers"]["icydog-demo-mcp"].get("type").is_none());
    assert_eq!(
        gemini["mcpServers"]["icydog-web-mcp"]["httpUrl"],
        "https://example.com/mcp"
    );
    assert!(gemini["mcpServers"]["icydog-web-mcp"].get("url").is_none());

    // OpenCode: local/remote entries in the `mcp` map.
    let opencode: serde_json::Value = serde_json::from_str(
        &fs::read_to_string(env.home.join(".config").join("opencode").join("opencode.json"))
            .unwrap(),
    )
    .unwrap();
    let local = &opencode["mcp"]["icydog-demo-mcp"];
    assert_eq!(local["type"], "local");
    assert_eq!(local["command"], serde_json::json!(["echo", "hello"]));
    assert_eq!(local["enabled"], true);
    assert_eq!(opencode["mcp"]["icydog-web-mcp"]["type"], "remote");
    assert_eq!(opencode["mcp"]["icydog-web-mcp"]["url"], "https://example.com/mcp");

    // Hermes: YAML section replaced in place, comments kept.
    let hermes_text = fs::read_to_string(&hermes_config).unwrap();
    assert!(hermes_text.contains("# keep"), "{hermes_text}");
    let hermes: serde_yaml::Value = serde_yaml::from_str(&hermes_text).unwrap();
    let servers = hermes["mcp_servers"].as_mapping().unwrap();
    let demo = servers
        .get(serde_yaml::Value::String("icydog-demo-mcp".into()))
        .unwrap();
    assert_eq!(demo["command"].as_str(), Some("echo"));
    assert_eq!(demo["enabled"].as_bool(), Some(true));
    let web = servers
        .get(serde_yaml::Value::String("icydog-web-mcp".into()))
        .unwrap();
    assert_eq!(web["url"].as_str(), Some("https://example.com/mcp"));
    assert_eq!(web["headers"]["X-Token"].as_str(), Some("abc"));

    // Pi / MiniMax Code / Oh My Pi.
    let pi: serde_json::Value = serde_json::from_str(
        &fs::read_to_string(env.home.join(".pi").join("agent").join("mcp.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(pi["mcpServers"]["icydog-demo-mcp"]["type"], "stdio");
    assert_eq!(pi["mcpServers"]["icydog-demo-mcp"]["enabled"], true);
    for path in [".minimax/mcp.json", ".omp/agent/mcp.json"] {
        let doc: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(env.home.join(path)).unwrap()).unwrap();
        assert_eq!(doc["mcpServers"]["icydog-demo-mcp"]["enabled"], true);
        assert_eq!(doc["mcpServers"]["icydog-web-mcp"]["type"], "http");
    }

    // Antigravity.
    let agy: serde_json::Value = serde_json::from_str(
        &fs::read_to_string(env.home.join(".gemini").join("config").join("mcp_config.json"))
            .unwrap(),
    )
    .unwrap();
    assert_eq!(agy["mcpServers"]["icydog-demo-mcp"]["disabled"], false);
    assert_eq!(agy["mcpServers"]["icydog-demo-mcp"]["type"], "stdio");

    // ZCode: nested `mcp.servers`.
    let zcode: serde_json::Value = serde_json::from_str(
        &fs::read_to_string(env.home.join(".zcode").join("cli").join("config.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(zcode["mcp"]["servers"]["icydog-demo-mcp"]["enabled"], true);
    assert_eq!(zcode["mcp"]["servers"]["icydog-demo-mcp"]["type"], "stdio");

    // DeepSeek Harness: web + desktop profiles.
    for profile in ["web", "desktop"] {
        let text = fs::read_to_string(
            env.home.join(".dsh").join("profiles").join(profile).join("cordis.patch.yml"),
        )
        .unwrap();
        assert!(text.contains("@deepseek-ai/dsh-mcp-client"), "{profile}: {text}");
        assert!(text.contains("icydog-demo-mcp"), "{profile}: {text}");
        assert!(text.contains("icydog-web-mcp"), "{profile}: {text}");
        assert!(text.contains("transport: streamable-http"), "{profile}: {text}");
    }

    // Disabling a config removes managed entries from every native format.
    let graph = ops::set_config_enabled(&env, "demo-mcp", false).unwrap();
    assert!(graph.apply_errors.is_empty(), "{:?}", graph.apply_errors);
    let codex: toml::Value = toml::from_str(&fs::read_to_string(&codex_config).unwrap()).unwrap();
    assert!(codex["mcp_servers"].get("icydog-demo-mcp").is_none());
    assert!(codex["mcp_servers"].get("icydog-web-mcp").is_some());
    let hermes_text = fs::read_to_string(&hermes_config).unwrap();
    assert!(!hermes_text.contains("icydog-demo-mcp"));
    assert!(hermes_text.contains("icydog-web-mcp"));
    let opencode: serde_json::Value = serde_json::from_str(
        &fs::read_to_string(env.home.join(".config").join("opencode").join("opencode.json"))
            .unwrap(),
    )
    .unwrap();
    assert!(opencode["mcp"].get("icydog-demo-mcp").is_none());
    assert!(opencode["mcp"].get("icydog-web-mcp").is_some());
    let dsh = fs::read_to_string(env.home.join(".dsh").join("profiles").join("web").join("cordis.patch.yml"))
        .unwrap();
    assert!(!dsh.contains("icydog-demo-mcp"));
    assert!(dsh.contains("icydog-web-mcp"));
    for client in clients {
        let agent = graph
            .agents
            .iter()
            .find(|a| a.id == format!("agent:{client}:global"))
            .unwrap();
        assert_eq!(agent.status, "ok", "{client}: {:?}", agent.message);
    }
}

#[test]
fn register_self_mcp_writes_native_formats_for_new_clients() {
    let (_tmp, env) = make_env();
    for dir in [".codex", ".gemini", ".config/opencode", ".hermes", ".dsh"] {
        fs::create_dir_all(env.real_home.join(dir)).unwrap();
    }
    let command = std::path::Path::new("C:/Program Files/icydog/icydog-desktop.exe");
    let statuses = ops::register_self_mcp(&env, command);
    assert_eq!(statuses.len(), 5);
    for status in &statuses {
        assert_eq!(status.state, "ok", "{}: {:?}", status.client, status.message);
    }

    let codex: toml::Value = toml::from_str(
        &fs::read_to_string(env.home.join(".codex").join("config.toml")).unwrap(),
    )
    .unwrap();
    assert_eq!(
        codex["mcp_servers"]["icydog"]["command"].as_str(),
        Some("C:/Program Files/icydog/icydog-desktop.exe")
    );
    assert_eq!(codex["mcp_servers"]["icydog"]["args"][0].as_str(), Some("mcp"));

    let opencode_path = env.home.join(".config").join("opencode").join("opencode.json");
    let opencode: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&opencode_path).unwrap()).unwrap();
    assert_eq!(opencode["mcp"]["icydog"]["type"], "local");
    assert_eq!(
        opencode["mcp"]["icydog"]["command"],
        serde_json::json!(["C:/Program Files/icydog/icydog-desktop.exe", "mcp", "--agent", "opencode"])
    );

    let hermes: serde_yaml::Value = serde_yaml::from_str(
        &fs::read_to_string(env.home.join(".hermes").join("config.yaml")).unwrap(),
    )
    .unwrap();
    assert_eq!(
        hermes["mcp_servers"]["icydog"]["command"].as_str(),
        Some("C:/Program Files/icydog/icydog-desktop.exe")
    );
    assert_eq!(hermes["mcp_servers"]["icydog"]["enabled"].as_bool(), Some(true));

    let dsh = fs::read_to_string(
        env.home.join(".dsh").join("profiles").join("web").join("cordis.patch.yml"),
    )
    .unwrap();
    assert!(dsh.contains("serverName: icydog"), "{dsh}");
    assert!(dsh.contains("mcp"), "{dsh}");

    let gemini: serde_json::Value = serde_json::from_str(
        &fs::read_to_string(env.home.join(".gemini").join("settings.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(
        gemini["mcpServers"]["icydog"]["command"],
        "C:/Program Files/icydog/icydog-desktop.exe"
    );

    // Idempotent: a second registration leaves the native files untouched.
    let before = fs::read_to_string(&opencode_path).unwrap();
    let again = ops::register_self_mcp(&env, command);
    assert!(again.iter().all(|status| status.state == "ok"));
    assert_eq!(fs::read_to_string(&opencode_path).unwrap(), before);
}

#[test]
fn refresh_adopts_unmanaged_mcp_from_new_clients() {
    let (_tmp, env) = make_env();
    for dir in [".codex", ".gemini", ".config/opencode"] {
        fs::create_dir_all(env.real_home.join(dir)).unwrap();
    }
    fs::create_dir_all(env.home.join(".codex")).unwrap();
    fs::write(
        env.home.join(".codex").join("config.toml"),
        "[mcp_servers.tavily]\ncommand = \"npx\"\nargs = [\"-y\", \"tavily-mcp\"]\n",
    )
    .unwrap();
    let gemini = env.home.join(".gemini").join("settings.json");
    fs::create_dir_all(gemini.parent().unwrap()).unwrap();
    fs::write(
        &gemini,
        r#"{"mcpServers":{"tavily":{"command":"npx","args":["-y","tavily-mcp"]}}}"#,
    )
    .unwrap();
    let opencode = env.home.join(".config").join("opencode").join("opencode.json");
    fs::create_dir_all(opencode.parent().unwrap()).unwrap();
    fs::write(
        &opencode,
        r#"{"mcp":{"tavily":{"type":"local","command":["npx","-y","tavily-mcp"],"enabled":true}}}"#,
    )
    .unwrap();

    let graph = ops::refresh_agents_with(&env, &offline).unwrap();
    assert_eq!(graph.packages.iter().filter(|p| p.name == "tavily").count(), 1);
    assert_eq!(
        graph.packages.iter().find(|p| p.name == "tavily").unwrap().kind,
        icydog_core::model::PackageKind::Mcp
    );
    for id in [
        "agent:codex:global",
        "agent:gemini-cli:global",
        "agent:opencode:global",
    ] {
        let agent = graph.agents.iter().find(|a| a.id == id).unwrap();
        assert_eq!(agent.status, "ok", "{id}: {:?}", agent.message);
        assert!(!agent.configs.is_empty(), "{id} was not bound");
    }

    let codex: toml::Value = toml::from_str(
        &fs::read_to_string(env.home.join(".codex").join("config.toml")).unwrap(),
    )
    .unwrap();
    assert!(codex["mcp_servers"].get("tavily").is_none());
    assert_eq!(codex["mcp_servers"]["icydog-tavily"]["command"].as_str(), Some("npx"));

    let gemini_doc: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&gemini).unwrap()).unwrap();
    assert!(gemini_doc["mcpServers"].get("tavily").is_none());
    assert_eq!(gemini_doc["mcpServers"]["icydog-tavily"]["command"], "npx");

    let opencode_doc: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&opencode).unwrap()).unwrap();
    assert!(opencode_doc["mcp"].get("tavily").is_none());
    assert_eq!(
        opencode_doc["mcp"]["icydog-tavily"]["command"],
        serde_json::json!(["npx", "-y", "tavily-mcp"])
    );
    assert_eq!(opencode_doc["mcp"]["icydog-tavily"]["enabled"], true);
}

#[test]
fn ignores_skills_only_client_dirs_and_prunes_stale_global_agents() {
    let (_tmp, env) = make_env();
    for path in [
        ".gemini/config/skills/apifox",
        ".grok/skills/apifox",
        ".minimax/skills/apifox",
        ".hermes/skills/apifox",
        ".copilot/skills/apifox",
        ".qoder/skills/apifox",
        ".qoder-cn/skills/apifox",
        ".codebuddy/skills/apifox",
        ".workbuddy/skills/apifox",
    ] {
        let dir = env.real_home.join(path);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("SKILL.md"), "demo").unwrap();
    }
    fs::create_dir_all(env.real_home.join(".claude")).unwrap();
    fs::create_dir_all(env.real_home.join(".codex")).unwrap();

    let graph = ops::get_graph(&env).unwrap();
    let ids: Vec<&str> = graph.agents.iter().map(|a| a.id.as_str()).collect();
    assert!(ids.contains(&"agent:claude-code:global"));
    assert!(ids.contains(&"agent:codex:global"));
    for client in [
        "gemini-cli", "antigravity", "grok-build", "minimax-code", "hermes",
        "copilot", "qoder", "codebuddy", "workbuddy",
    ] {
        assert!(
            !ids.contains(&format!("agent:{client}:global").as_str()),
            "{client} should not be detected from skills-only directory"
        );
    }

    // The self MCP is bound to detected agents only; once a client is no
    // longer detected its agent (holding only that auto binding) is pruned.
    let command = std::path::Path::new("C:/icydog/icydog-desktop.exe");
    ops::register_self_mcp(&env, command);
    fs::remove_dir_all(env.real_home.join(".codex")).unwrap();
    let graph = ops::get_graph(&env).unwrap();
    assert!(graph.agents.iter().any(|a| a.id == "agent:claude-code:global"));
    assert!(!graph.agents.iter().any(|a| a.id == "agent:codex:global"));
    // A later write persists the pruned state.
    ops::set_config_enabled(&env, "icydog", true).unwrap();
    let saved = fs::read_to_string(env.paths.state_file()).unwrap();
    assert!(!saved.contains("codex:global"), "{saved}");
}

#[cfg(windows)]
#[test]
fn inspect_skill_links_while_another_reader_holds_them() {
    use std::os::windows::fs::OpenOptionsExt;

    let (tmp, env) = make_env();
    let skill_src = tmp.path().join("src-skill");
    write_skill(&skill_src, "demo");
    let project = tmp.path().join("project");
    fs::create_dir_all(&project).unwrap();
    mark_project_used(&env, &project, &["claude-code", "kimi-code"]);
    ops::import_package(
        &env,
        &skill_src.to_string_lossy(),
        Some("demo".to_string()),
        None,
    )
    .unwrap();
    ops::add_project_agent(&env, &project.to_string_lossy()).unwrap();
    let agent_id = format!(
        "{}:project:{}",
        icydog_core::adapters::CLIENT_ALL,
        icydog_core::store::path_string(&project.canonicalize().unwrap())
    );
    ops::create_config(&env, "cfg", "demo").unwrap();
    ops::bind_agent_config(&env, &agent_id, "cfg").unwrap();

    let link = project.join(".claude").join("skills").join("demo");
    // A concurrent icydog inspection holds the reparse point open with shared
    // access; exclusive opens would fail with a sharing violation.
    let _held = fs::OpenOptions::new()
        .read(true)
        .custom_flags(0x0200_0000 | 0x0020_0000) // FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT
        .open(&link)
        .unwrap();

    let graph = ops::get_graph(&env).unwrap();
    let agent = graph
        .agents
        .iter()
        .find(|a| a.id == format!("agent:{agent_id}"))
        .unwrap();
    assert_eq!(agent.status, "ok", "{:?}", agent.message);
}

#[test]
fn claude_plugins_list_and_toggle_native_config() {
    let (tmp, mut env) = make_env();
    // Pin kimi_root away from KIMI_CODE_HOME so the test never touches real config.
    env.sandbox = Some(env.home.clone());
    fs::create_dir_all(env.real_home.join(".claude")).unwrap();
    let root = env.home.join(".claude");
    let plugin_dir = root.join("plugins/cache/demo/market/demo/1.2.0");
    fs::create_dir_all(plugin_dir.join(".claude-plugin")).unwrap();
    fs::write(
        plugin_dir.join(".claude-plugin/plugin.json"),
        r#"{"name":"Demo Plugin","version":"1.2.0","description":"demo desc"}"#,
    )
    .unwrap();
    fs::create_dir_all(root.join("plugins")).unwrap();
    fs::write(
        root.join("plugins/installed_plugins.json"),
        serde_json::json!({
            "version": 2,
            "plugins": {
                "demo@market": [{
                    "scope": "user",
                    "installPath": plugin_dir.to_string_lossy(),
                    "version": "1.2.0"
                }]
            }
        })
        .to_string(),
    )
    .unwrap();
    fs::write(
        root.join("settings.json"),
        r#"{"model":"opus","enabledPlugins":{"other@m":true}}"#,
    )
    .unwrap();

    let listed = ops::agent_plugins(&env, "claude-code:global").unwrap();
    assert!(listed.supported);
    assert_eq!(listed.plugins.len(), 1);
    assert_eq!(listed.plugins[0].id, "demo@market");
    assert_eq!(listed.plugins[0].name, "Demo Plugin");
    assert_eq!(listed.plugins[0].version.as_deref(), Some("1.2.0"));
    assert_eq!(listed.plugins[0].description.as_deref(), Some("demo desc"));
    assert!(!listed.plugins[0].enabled);

    let toggled = ops::set_agent_plugin_enabled(&env, "claude-code:global", "demo@market", true).unwrap();
    assert!(toggled.plugins[0].enabled);
    let settings: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(root.join("settings.json")).unwrap()).unwrap();
    assert_eq!(settings["model"], "opus");
    assert_eq!(settings["enabledPlugins"]["other@m"], true);
    assert_eq!(settings["enabledPlugins"]["demo@market"], true);

    let err = ops::set_agent_plugin_enabled(&env, "claude-code:global", "missing@m", false).unwrap_err();
    assert!(err.to_string().contains("plugin not found: missing@m"), "{err}");
    ops::prepare_uninstall(&env).unwrap();
    let restored = ops::agent_plugins(&env, "claude-code:global").unwrap();
    assert!(!restored.plugins[0].enabled);
    let after: serde_json::Value =
        serde_json::from_slice(&fs::read(root.join("settings.json")).unwrap()).unwrap();
    assert_eq!(after["model"], "opus");
    assert_eq!(after["enabledPlugins"]["other@m"], true);

    // Project agents and clients without a plugin registry are unsupported.
    let project = tmp.path().join("project");
    fs::create_dir_all(&project).unwrap();
    ops::add_project_agent(&env, &project.to_string_lossy()).unwrap();
    let project_id = format!(
        "{}:project:{}",
        icydog_core::adapters::CLIENT_ALL,
        icydog_core::store::path_string(&project.canonicalize().unwrap())
    );
    assert!(!ops::agent_plugins(&env, &project_id).unwrap().supported);
}

#[test]
fn kimi_plugins_list_and_toggle_native_config() {
    let (_tmp, mut env) = make_env();
    env.sandbox = Some(env.home.clone());
    fs::create_dir_all(env.real_home.join(".kimi-code")).unwrap();
    let root = env.home.join(".kimi-code");
    let plugin_dir = root.join("plugins/managed/demo");
    fs::create_dir_all(&plugin_dir).unwrap();
    fs::write(
        plugin_dir.join("kimi.plugin.json"),
        r#"{"name":"Demo","version":"0.3.0","description":"kimi demo"}"#,
    )
    .unwrap();
    fs::write(
        root.join("plugins/installed.json"),
        serde_json::json!({
            "version": 1,
            "plugins": [{
                "id": "demo",
                "root": plugin_dir.to_string_lossy(),
                "source": "github",
                "enabled": true
            }, {
                "id": "bare",
                "root": plugin_dir.to_string_lossy()
            }]
        })
        .to_string(),
    )
    .unwrap();

    let listed = ops::agent_plugins(&env, "kimi-code:global").unwrap();
    assert!(listed.supported);
    assert_eq!(listed.plugins.len(), 2);
    assert_eq!(listed.plugins[0].name, "Demo");
    assert_eq!(listed.plugins[0].version.as_deref(), Some("0.3.0"));
    assert!(listed.plugins[0].enabled);
    assert!(!listed.plugins[1].enabled);

    let toggled = ops::set_agent_plugin_enabled(&env, "kimi-code:global", "demo", false).unwrap();
    assert!(!toggled.plugins[0].enabled);
    let doc: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(root.join("plugins/installed.json")).unwrap()).unwrap();
    assert_eq!(doc["plugins"][0]["source"], "github");
    assert_eq!(doc["plugins"][0]["enabled"], false);
    assert_eq!(doc["plugins"][1]["id"], "bare");
    assert!(doc["plugins"][1].get("enabled").is_none());

    let err = ops::set_agent_plugin_enabled(&env, "kimi-code:global", "nope", true).unwrap_err();
    assert!(err.to_string().contains("plugin not found: nope"), "{err}");
}

#[test]
fn codex_plugins_read_native_switches_and_keep_user_settings() {
    let (_tmp, env) = make_env();
    fs::create_dir_all(env.real_home.join(".codex")).unwrap();
    let root = env.home.join(".codex");
    let cache = root.join("plugins/cache/example");
    for (dir, version) in [
        ("notes/1.9.0", "1.9.0"),
        ("notes/1.10.0", "1.10.0"),
        ("gone/1.0.0", "1.0.0"),
    ] {
        let manifest = cache.join(dir).join(".codex-plugin");
        fs::create_dir_all(&manifest).unwrap();
        fs::write(
            manifest.join("plugin.json"),
            serde_json::json!({
                "name": dir.split('/').next().unwrap(), "version": version,
                "interface": {"displayName": "Notes"}, "description": "Take notes"
            })
            .to_string(),
        )
        .unwrap();
    }
    let path = root.join("config.toml");
    let empty = ops::agent_plugins(&env, "codex:global").unwrap();
    assert!(empty.supported && empty.plugins.is_empty());
    assert!(!path.exists());

    let text = concat!(
        "\u{feff}# 用户偏好\r\n",
        "plugins.'notes@other'.enabled=false # local\r\n",
        "[plugins._default]\r\nenabled = false\r\n",
        "[plugins.\"notes@example\"]\r\nenabled  = true  # toggle\r\n",
        "[plugins.\"notes@example\".mcp_servers.test]\r\nenabled = false\r\n",
        "[plugins.'inherited@example'.mcp_servers.test]\r\nenabled = true\r\n",
        "[mcp_servers.node_repl]\r\ncommand = 'node'"
    );
    fs::write(&path, text).unwrap();
    let plugins = ops::agent_plugins(&env, "codex:global").unwrap().plugins;
    assert_eq!(plugins.len(), 2);
    let notes = plugins.iter().find(|p| p.id == "notes@example").unwrap();
    assert_eq!(notes.name, "Notes");
    assert_eq!(notes.description.as_deref(), Some("Take notes"));
    assert_eq!(notes.version.as_deref(), Some("1.10.0"));
    assert!(notes.enabled);
    assert!(plugins.iter().any(|p| p.id == "notes@other" && !p.enabled));
    let set =
        |id, enabled| ops::set_agent_plugin_enabled(&env, "codex:global", id, enabled).unwrap();
    set("notes@example", true);
    assert!(ops::get_state(&env).unwrap().original_plugins.is_empty());
    assert!(
        set("notes@example", false)
            .plugins
            .iter()
            .all(|p| !p.enabled)
    );
    assert_eq!(
        fs::read_to_string(&path).unwrap(),
        text.replace("= true  #", "= false  #")
    );
    set("notes@example", true);
    set("notes@other", true);
    assert_eq!(
        fs::read_to_string(&path).unwrap(),
        text.replace("=false #", "=true #")
    );
    set("notes@other", false);
    assert_eq!(fs::read_to_string(&path).unwrap(), text);
    assert!(ops::get_state(&env).unwrap().original_plugins.is_empty());
    assert!(!env.real_home.join(".codex/config.toml").exists());
}

#[test]
fn codex_account_isolated_mode_keeps_cached_files_out_of_the_installed_count() {
    let (_tmp, env) = make_env();
    fs::create_dir_all(env.real_home.join(".codex")).unwrap();
    let root = env.home.join(".codex");
    let cached = root.join("plugins/cache/openai-curated-remote/audiogen/1.0/.codex-plugin");
    fs::create_dir_all(&cached).unwrap();
    fs::write(cached.join("plugin.json"), r#"{"name":"audiogen"}"#).unwrap();
    let listing = ops::agent_plugins(&env, "codex:global").unwrap();
    assert!(listing.supported && listing.partial && listing.plugins.is_empty());
    assert_eq!(serde_json::to_value(listing).unwrap()["accountIssue"], "isolated");
    assert!(!root.join("config.toml").exists());
}

#[test]
fn codex_plugins_hide_managed_entries_and_block_direct_writes() {
    let (_tmp, env) = make_env();
    fs::create_dir_all(env.real_home.join(".codex")).unwrap();
    let path = env.home.join(".codex/config.toml");
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let mut config = String::new();
    let mut ids = Vec::new();
    for (market, count) in [("openai-bundled", 6), ("openai-primary-runtime", 5)] {
        for index in 0..count {
            ids.push(format!("component-{index}@{market}"));
        }
    }
    ids.push("github@openai-curated-remote".to_string());
    for id in &ids {
        config.push_str(&format!("[plugins.'{id}']\nenabled = true\n"));
    }
    config.push_str("[plugins.'github@studio']\nenabled = false\n");
    fs::write(&path, &config).unwrap();
    let listed = ops::agent_plugins(&env, "codex:global").unwrap();
    assert!(listed.partial);
    assert_eq!(listed.plugins.len(), 1);
    assert_eq!(listed.plugins[0].id, "github@studio");
    assert!(!listed.plugins[0].read_only);
    for id in &ids {
        assert!(ops::set_agent_plugin_enabled(&env, "codex:global", id, false).is_err());
    }
    assert_eq!(fs::read_to_string(&path).unwrap(), config);
    assert!(ops::get_state(&env).unwrap().original_plugins.is_empty());
}

#[test]
fn codex_uninstall_can_restore_legacy_hidden_switches_without_recreating_entries() {
    let (_tmp, env) = make_env();
    fs::create_dir_all(env.real_home.join(".codex")).unwrap();
    let path = env.home.join(".codex/config.toml");
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let original = concat!(
        "\u{feff}[plugins]\r\n",
        "'docs@openai-primary-runtime' = {enabled=true} # original\r\n",
        "'tool@openai-bundled' = {enabled=false}\r\n",
        "'new@openai-bundled' = {enabled=true} # user\r\n"
    );
    fs::write(&path, original.replacen("enabled=false", "enabled=true", 1)
        .replacen("enabled=true", "enabled=false", 1)).unwrap();
    let mut state = ops::get_state(&env).unwrap();
    state.original_plugins.insert("codex".into(), [
        ("docs@openai-primary-runtime".to_owned(), true),
        ("tool@openai-bundled".to_owned(), false),
        ("removed@openai-bundled".to_owned(), true),
    ].into());
    icydog_core::state::save_state_to(&env.paths, &state).unwrap();
    ops::prepare_uninstall(&env).unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), original);
}

#[test]
fn codex_plugins_uninstall_restores_inline_switch_and_skips_removed_entries() {
    let (_tmp, env) = make_env();
    fs::create_dir_all(env.real_home.join(".codex")).unwrap();
    let path = env.home.join(".codex/config.toml");
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let original = "[plugins]\n'notes@local' = { enabled = false, extra = 42 }\n";
    let removed = "'old@local' = { enabled = true }\n";
    fs::write(&path, format!("{original}{removed}")).unwrap();
    ops::set_agent_plugin_enabled(&env, "codex:global", "notes@local", true).unwrap();
    ops::set_agent_plugin_enabled(&env, "codex:global", "old@local", false).unwrap();
    let changed = fs::read_to_string(&path).unwrap();
    assert!(changed.contains("enabled = true, extra = 42"));
    let user_edit = original.replace("42", "77");
    fs::write(&path, user_edit.replace("false", "true")).unwrap();
    ops::prepare_uninstall(&env).unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), user_edit);
}

#[test]
fn codex_plugins_reject_bad_config_and_unregistered_ids_without_writing() {
    let (_tmp, env) = make_env();
    fs::create_dir_all(env.real_home.join(".codex")).unwrap();
    let path = env.home.join(".codex/config.toml");
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    for bad in [
        "[plugins\nkey = 'private'",
        "plugins = 1",
        "plugins.'x@m'.enabled = 'private'",
    ] {
        fs::write(&path, bad).unwrap();
        let err = ops::agent_plugins(&env, "codex:global").unwrap_err();
        assert!(!err.to_string().contains("private"));
        assert!(ops::set_agent_plugin_enabled(&env, "codex:global", "x@m", false).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), bad);
    }
    let text = "[plugins]\n'../x@m' = { enabled = true }\n_default = { enabled = true }\n";
    fs::write(&path, text).unwrap();
    for id in ["x@m", "../x@m", "_default"] {
        assert!(ops::set_agent_plugin_enabled(&env, "codex:global", id, false).is_err());
    }
    assert_eq!(fs::read_to_string(&path).unwrap(), text);
    assert!(ops::get_state(&env).unwrap().original_plugins.is_empty());
}

#[test]
fn codex_plugins_leave_project_config_and_non_files_alone() {
    let (tmp, env) = make_env();
    fs::create_dir_all(env.real_home.join(".codex")).unwrap();
    let project = tmp.path().join("project");
    fs::create_dir_all(project.join(".codex")).unwrap();
    let path = project.join(".codex/config.toml");
    let text = "plugins.'notes@example'.enabled = true\n";
    fs::write(&path, text).unwrap();
    ops::add_project_agent(&env, project.to_str().unwrap()).unwrap();
    let state = ops::get_state(&env).unwrap();
    let id = state
        .agents
        .keys()
        .find(|k| k.starts_with("*:project:"))
        .unwrap();
    assert!(!ops::agent_plugins(&env, id).unwrap().supported);
    assert!(ops::set_agent_plugin_enabled(&env, id, "notes@example", false).is_err());
    assert_eq!(fs::read_to_string(&path).unwrap(), text);
    let config = env.home.join(".codex/config.toml");
    fs::create_dir_all(&config).unwrap();
    assert!(ops::agent_plugins(&env, "codex:global").is_err());
    assert!(config.is_dir());
}

#[test]
fn unsupported_client_reports_no_plugin_support() {
    let (_tmp, mut env) = make_env();
    env.sandbox = Some(env.home.clone());
    fs::create_dir_all(env.real_home.join(".grok")).unwrap();
    let listed = ops::agent_plugins(&env, "grok-build:global").unwrap();
    assert!(!listed.supported);
    assert!(listed.plugins.is_empty());
    let err = ops::set_agent_plugin_enabled(&env, "grok-build:global", "x", true).unwrap_err();
    assert!(err.to_string().contains("client does not support plugins: grok-build"), "{err}");
}

#[test]
fn opencode_plugins_list_and_toggle_native_config() {
    let (_tmp, mut env) = make_env();
    env.sandbox = Some(env.home.clone());
    fs::create_dir_all(env.real_home.join(".config/opencode")).unwrap();
    let path = env.home.join(".config/opencode/opencode.json");
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, r#"{"theme":"dark","plugins":["a-plugin","-b-plugin"]}"#).unwrap();

    let listed = ops::agent_plugins(&env, "opencode:global").unwrap();
    assert!(listed.supported);
    let by_id = |list: &icydog_core::plugins::AgentPlugins, id: &str| {
        list.plugins.iter().find(|p| p.id == id).cloned()
    };
    assert!(by_id(&listed, "a-plugin").unwrap().enabled);
    assert!(!by_id(&listed, "b-plugin").unwrap().enabled);

    let toggled = ops::set_agent_plugin_enabled(&env, "opencode:global", "a-plugin", false).unwrap();
    assert!(!by_id(&toggled, "a-plugin").unwrap().enabled);
    let toggled = ops::set_agent_plugin_enabled(&env, "opencode:global", "b-plugin", true).unwrap();
    assert!(by_id(&toggled, "b-plugin").unwrap().enabled);
    let doc: serde_json::Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(doc["theme"], "dark");
    assert_eq!(doc["plugins"], serde_json::json!(["-a-plugin", "b-plugin"]));

    let err = ops::set_agent_plugin_enabled(&env, "opencode:global", "missing", true).unwrap_err();
    assert!(err.to_string().contains("plugin not found: missing"), "{err}");
}

#[test]
fn opencode_plugins_respect_order_wildcards_and_object_options() {
    let (_tmp, mut env) = make_env();
    env.sandbox = Some(env.home.clone());
    fs::create_dir_all(env.real_home.join(".config/opencode")).unwrap();
    let path = env.home.join(".config/opencode/opencode.json");
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(
        &path,
        r#"{"plugins":["-old-plugin","*","-example.*",{"package":"@acme/plugin","options":{"strict":true}}]}"#,
    )
    .unwrap();

    let listed = ops::agent_plugins(&env, "opencode:global").unwrap();
    let ids: Vec<&str> = listed.plugins.iter().map(|p| p.id.as_str()).collect();
    // 通配指令不出现在插件列表里；`-old-plugin` 被后面的 `*` 重新启用。
    assert_eq!(ids, vec!["old-plugin", "@acme/plugin"]);
    assert!(listed.plugins.iter().all(|p| p.enabled));

    let toggled =
        ops::set_agent_plugin_enabled(&env, "opencode:global", "old-plugin", false).unwrap();
    assert!(!toggled.plugins.iter().find(|p| p.id == "old-plugin").unwrap().enabled);
    let toggled =
        ops::set_agent_plugin_enabled(&env, "opencode:global", "@acme/plugin", false).unwrap();
    assert!(!toggled.plugins.iter().find(|p| p.id == "@acme/plugin").unwrap().enabled);
    let toggled =
        ops::set_agent_plugin_enabled(&env, "opencode:global", "@acme/plugin", true).unwrap();
    assert!(toggled.plugins.iter().find(|p| p.id == "@acme/plugin").unwrap().enabled);

    let doc: serde_json::Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    let items = doc["plugins"].as_array().unwrap();
    assert_eq!(items[0], serde_json::json!("*"));
    assert_eq!(items[1], serde_json::json!("-example.*"));
    assert_eq!(
        items[2],
        serde_json::json!({"package": "@acme/plugin", "options": {"strict": true}})
    );

    for wildcard in ["*", "example.*"] {
        let err =
            ops::set_agent_plugin_enabled(&env, "opencode:global", wildcard, false).unwrap_err();
        assert!(err.to_string().contains("plugin not found"), "{err}");
    }
}

#[test]
fn gemini_plugins_list_and_toggle_native_config() {
    let (_tmp, mut env) = make_env();
    env.sandbox = Some(env.home.clone());
    fs::create_dir_all(env.real_home.join(".gemini")).unwrap();
    let ext_dir = env.home.join(".gemini/extensions");
    for (dir, manifest) in [
        ("one", r#"{"name":"one","version":"1.0.0","description":"first"}"#),
        ("two", r#"{"name":"two","version":"2.0.0"}"#),
    ] {
        let path = ext_dir.join(dir);
        fs::create_dir_all(&path).unwrap();
        fs::write(path.join("gemini-extension.json"), manifest).unwrap();
    }
    let enablement = ext_dir.join("extension-enablement.json");
    fs::write(
        &enablement,
        r#"{"two":{"overrides":["!/*"]},"other":{"overrides":["!/proj/*"]}}"#,
    )
    .unwrap();

    let listed = ops::agent_plugins(&env, "gemini-cli:global").unwrap();
    assert!(listed.supported);
    let one = listed.plugins.iter().find(|p| p.id == "one").unwrap();
    assert!(one.enabled);
    assert_eq!(one.version.as_deref(), Some("1.0.0"));
    assert_eq!(one.description.as_deref(), Some("first"));
    let two = listed.plugins.iter().find(|p| p.id == "two").unwrap();
    assert!(!two.enabled);

    let toggled = ops::set_agent_plugin_enabled(&env, "gemini-cli:global", "one", false).unwrap();
    assert!(!toggled.plugins.iter().find(|p| p.id == "one").unwrap().enabled);
    let toggled = ops::set_agent_plugin_enabled(&env, "gemini-cli:global", "two", true).unwrap();
    assert!(toggled.plugins.iter().find(|p| p.id == "two").unwrap().enabled);
    let doc: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&enablement).unwrap()).unwrap();
    assert_eq!(doc["one"]["overrides"], serde_json::json!(["!/*"]));
    assert_eq!(doc["two"]["overrides"], serde_json::json!([]));
    assert_eq!(doc["other"]["overrides"], serde_json::json!(["!/proj/*"]));

    let err = ops::set_agent_plugin_enabled(&env, "gemini-cli:global", "nope", true).unwrap_err();
    assert!(err.to_string().contains("plugin not found: nope"), "{err}");
}

#[test]
fn pi_plugins_list_and_toggle_native_config() {
    let (_tmp, mut env) = make_env();
    env.sandbox = Some(env.home.clone());
    fs::create_dir_all(env.real_home.join(".pi/agent")).unwrap();
    let path = env.home.join(".pi/agent/settings.json");
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(
        &path,
        r#"{"packages":["npm:foo",{"source":"npm:bar","skills":["x"]}]}"#,
    )
    .unwrap();

    let listed = ops::agent_plugins(&env, "pi:global").unwrap();
    assert!(listed.supported);
    assert_eq!(listed.plugins.len(), 2);
    assert!(listed.plugins.iter().all(|p| p.enabled));

    let toggled = ops::set_agent_plugin_enabled(&env, "pi:global", "npm:foo", false).unwrap();
    assert!(!toggled.plugins.iter().find(|p| p.id == "npm:foo").unwrap().enabled);
    let toggled = ops::set_agent_plugin_enabled(&env, "pi:global", "npm:foo", true).unwrap();
    assert!(toggled.plugins.iter().find(|p| p.id == "npm:foo").unwrap().enabled);
    let doc: serde_json::Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(doc["packages"][0], "npm:foo");

    let err = ops::set_agent_plugin_enabled(&env, "pi:global", "missing", true).unwrap_err();
    assert!(err.to_string().contains("plugin not found: missing"), "{err}");
}

#[test]
fn hermes_plugins_list_and_toggle_native_config() {
    let (_tmp, mut env) = make_env();
    env.sandbox = Some(env.home.clone());
    fs::create_dir_all(env.real_home.join(".hermes")).unwrap();
    let root = env.home.join(".hermes");
    let plugin_dir = root.join("plugins/demo");
    fs::create_dir_all(&plugin_dir).unwrap();
    fs::write(
        plugin_dir.join("plugin.yaml"),
        "name: demo-plugin\nversion: 1.0.0\ndescription: demo\n",
    )
    .unwrap();
    let config = root.join("config.yaml");
    fs::write(
        &config,
        "model: x\nplugins:\n  enabled:\n    - demo-plugin\n  entries:\n    sprites:\n      settings:\n        a: 1\n",
    )
    .unwrap();

    let listed = ops::agent_plugins(&env, "hermes:global").unwrap();
    assert!(listed.supported);
    assert_eq!(listed.plugins.len(), 1);
    assert_eq!(listed.plugins[0].name, "demo-plugin");
    assert!(listed.plugins[0].enabled);

    let toggled = ops::set_agent_plugin_enabled(&env, "hermes:global", "demo", false).unwrap();
    assert!(!toggled.plugins[0].enabled);
    let saved: serde_yaml::Value = serde_yaml::from_str(&fs::read_to_string(&config).unwrap()).unwrap();
    assert_eq!(saved["model"].as_str(), Some("x"));
    assert_eq!(saved["plugins"]["entries"]["sprites"]["settings"]["a"].as_i64(), Some(1));
    let toggled = ops::set_agent_plugin_enabled(&env, "hermes:global", "demo", true).unwrap();
    assert!(toggled.plugins[0].enabled);

    let err = ops::set_agent_plugin_enabled(&env, "hermes:global", "nope", true).unwrap_err();
    assert!(err.to_string().contains("plugin not found: nope"), "{err}");
}

#[test]
fn oh_my_pi_plugins_list_and_toggle_native_config() {
    let (_tmp, mut env) = make_env();
    env.sandbox = Some(env.home.clone());
    fs::create_dir_all(env.real_home.join(".omp/agent")).unwrap();
    let path = env.home.join(".omp/agent/config.yml");
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(
        &path,
        "extensions:\n  - ./ext/foo.ts\n  - ./ext/bar.ts\ndisabledExtensions:\n  - ./ext/bar.ts\n",
    )
    .unwrap();

    let listed = ops::agent_plugins(&env, "oh-my-pi:global").unwrap();
    assert!(listed.supported);
    assert!(listed.plugins.iter().find(|p| p.id == "./ext/foo.ts").unwrap().enabled);
    assert!(!listed.plugins.iter().find(|p| p.id == "./ext/bar.ts").unwrap().enabled);

    let toggled = ops::set_agent_plugin_enabled(&env, "oh-my-pi:global", "./ext/bar.ts", true).unwrap();
    assert!(toggled.plugins.iter().find(|p| p.id == "./ext/bar.ts").unwrap().enabled);
    let toggled = ops::set_agent_plugin_enabled(&env, "oh-my-pi:global", "./ext/foo.ts", false).unwrap();
    assert!(!toggled.plugins.iter().find(|p| p.id == "./ext/foo.ts").unwrap().enabled);

    let err = ops::set_agent_plugin_enabled(&env, "oh-my-pi:global", "missing", true).unwrap_err();
    assert!(err.to_string().contains("plugin not found: missing"), "{err}");
}

#[test]
fn zcode_plugins_list_and_toggle_native_config() {
    let (_tmp, mut env) = make_env();
    env.sandbox = Some(env.home.clone());
    fs::create_dir_all(env.real_home.join(".zcode")).unwrap();
    let root = env.home.join(".zcode");
    for (version, tag) in [("0.5.3", "old"), ("0.6.0", "new")] {
        let dir = root.join("cli/plugins/cache/zcode-plugins-official/demo").join(version);
        fs::create_dir_all(dir.join(".zcode-plugin")).unwrap();
        fs::write(
            dir.join(".zcode-plugin/plugin.json"),
            format!(r#"{{"name":"Demo","version":"{version}","description":"{tag}"}}"#),
        )
        .unwrap();
    }
    let config = root.join("cli/config.json");
    fs::write(
        &config,
        r#"{"mcp":{"servers":{}},"enabledPlugins":{"off@other":false}}"#,
    )
    .unwrap();

    let listed = ops::agent_plugins(&env, "zcode:global").unwrap();
    assert!(listed.supported);
    assert_eq!(listed.plugins.len(), 1);
    assert_eq!(listed.plugins[0].id, "demo@zcode-plugins-official");
    assert_eq!(listed.plugins[0].version.as_deref(), Some("0.6.0"));
    assert_eq!(listed.plugins[0].description.as_deref(), Some("new"));
    assert!(listed.plugins[0].enabled);

    let toggled = ops::set_agent_plugin_enabled(&env, "zcode:global", "demo@zcode-plugins-official", false).unwrap();
    assert!(!toggled.plugins[0].enabled);
    let doc: serde_json::Value = serde_json::from_str(&fs::read_to_string(&config).unwrap()).unwrap();
    assert!(doc["mcp"]["servers"].is_object());
    assert_eq!(doc["enabledPlugins"]["off@other"], false);
    assert_eq!(doc["enabledPlugins"]["demo@zcode-plugins-official"], false);

    let toggled = ops::set_agent_plugin_enabled(&env, "zcode:global", "demo@zcode-plugins-official", true).unwrap();
    assert!(toggled.plugins[0].enabled);
    let err = ops::set_agent_plugin_enabled(&env, "zcode:global", "nope@m", true).unwrap_err();
    assert!(err.to_string().contains("plugin not found: nope@m"), "{err}");
}

#[test]
fn self_registration_preserves_user_edits_after_binding() {
    let (_tmp, env) = make_env();
    fs::create_dir_all(env.real_home.join(".claude")).unwrap();
    let file = env.home.join(".claude.json");
    let command = env.home.join("icydog-desktop.exe");
    ops::ensure_self_mcp_package(&env, &command).unwrap();
    let user = r#"{"mcpServers":{"icydog":{"command":"custom","args":["mcp"],"env":{"KEEP":"1"}}}}"#;
    fs::write(&file, user).unwrap();
    let statuses = ops::register_self_mcp(&env, &command);
    assert_eq!(fs::read_to_string(&file).unwrap(), user);
    assert_eq!(statuses[0].state, "conflict");
    assert_eq!(ops::get_graph(&env).unwrap().agents[0].status, "conflict");
    assert!(!ops::apply_all(&env).unwrap().errors.is_empty());
    assert!(!ops::doctor(&env, true).unwrap().errors.is_empty());
    assert_eq!(fs::read_to_string(&file).unwrap(), user);
}

#[test]
fn self_registration_recovers_from_lost_state() {
    let (_tmp, env) = make_env();
    fs::create_dir_all(env.real_home.join(".claude")).unwrap();
    let command = env.home.join("icydog-desktop.exe");
    ops::ensure_self_mcp_package(&env, &command).unwrap();
    fs::remove_file(env.paths.state_file()).unwrap();
    ops::ensure_self_mcp_package(&env, &command).unwrap();
    let state = ops::get_state(&env).unwrap();
    assert!(state.packages.contains_key("icydog"));
    assert_eq!(ops::get_graph(&env).unwrap().agents[0].status, "ok");
}

#[test]
fn self_registration_checks_config_before_creating_snapshot() {
    let (tmp, env) = make_env();
    let src = tmp.path().join("src");
    write_skill(&src, "other");
    ops::import_package(&env, &src.to_string_lossy(), Some("other".into()), None).unwrap();
    ops::create_config(&env, "icydog", "other").unwrap();
    assert!(ops::ensure_self_mcp_package(&env, &env.home.join("icydog-desktop.exe")).is_err());
    assert!(!env.paths.store_dir().join("icydog").exists());
}

#[test]
fn restore_preserves_custom_icydog_path_and_env() {
    let (_tmp, env) = make_env();
    fs::create_dir_all(env.real_home.join(".claude")).unwrap();
    let file = env.home.join(".claude.json");
    let user = r#"{"mcpServers":{"icydog":{"command":"custom/icydog.exe","args":["mcp"],"env":{"KEEP":"1"}}}}"#;
    fs::write(&file, user).unwrap();
    ops::ensure_self_mcp_package(&env, &env.home.join("icydog-desktop.exe")).unwrap();
    assert_eq!(fs::read_to_string(&file).unwrap(), user);
    let report = ops::restore_all(&env).unwrap();
    assert!(report.errors.is_empty());
    assert_eq!(fs::read_to_string(&file).unwrap(), user);
}

#[test]
fn restore_preserves_failed_agent_bindings_for_retry() {
    let (_tmp, env) = make_env();
    fs::create_dir_all(env.real_home.join(".claude")).unwrap();
    fs::create_dir_all(env.real_home.join(".kimi-code")).unwrap();
    ops::ensure_self_mcp_package(&env, &env.home.join("icydog-desktop.exe")).unwrap();
    let file = env.home.join(".claude.json");
    let original = fs::read_to_string(&file).unwrap();
    fs::write(&file, "broken").unwrap();
    let report = ops::restore_all(&env).unwrap();
    assert!(!report.errors.is_empty());
    let state = ops::get_state(&env).unwrap();
    assert!(state.agents["kimi-code:global"].configs.is_empty());
    assert_eq!(state.agents["claude-code:global"].configs, ["icydog"]);
    fs::write(&file, original).unwrap();
    let report = ops::restore_all(&env).unwrap();
    assert!(report.errors.is_empty());
    assert!(ops::get_state(&env).unwrap().agents["claude-code:global"].configs.is_empty());
}

#[test]
fn project_apply_preserves_unmanaged_empty_client_directories() {
    let (tmp, env) = make_env();
    let project = tmp.path().join("project");
    let skills = project.join(".claude/skills");
    fs::create_dir_all(&skills).unwrap();
    fs::create_dir_all(project.join(".kimi-code")).unwrap();
    ops::add_project_agent(&env, &project.to_string_lossy()).unwrap();
    ops::apply_all(&env).unwrap();
    assert!(skills.is_dir());
    assert!(project.join(".kimi-code").is_dir());
}

#[test]
fn refresh_skips_skills_with_repository_data() {
    let (_tmp, env) = make_env();
    fs::create_dir_all(env.real_home.join(".claude")).unwrap();
    let skill = env.home.join(".claude/skills/checkout");
    write_skill(&skill, "checkout");
    fs::create_dir_all(skill.join(".git")).unwrap();
    fs::write(skill.join(".git/HEAD"), "ref: refs/heads/main").unwrap();
    ops::refresh_agents_with(&env, &offline).unwrap();
    assert_eq!(fs::read_to_string(skill.join(".git/HEAD")).unwrap(), "ref: refs/heads/main");
    assert!(!env.paths.store_dir().join("checkout").exists());
}

#[test]
fn refresh_skips_skills_with_nested_links() {
    let (tmp, env) = make_env();
    fs::create_dir_all(env.real_home.join(".claude")).unwrap();
    let skill = env.home.join(".claude/skills/nested");
    write_skill(&skill, "nested");
    let other = tmp.path().join("other");
    fs::create_dir_all(&other).unwrap();
    fs::write(other.join("fixture"), "ok").unwrap();
    let link = skill.join("external");
    #[cfg(windows)]
    junction::create(&other, &link).unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(&other, &link).unwrap();
    ops::refresh_agents_with(&env, &offline).unwrap();
    assert_eq!(fs::canonicalize(link).unwrap(), fs::canonicalize(other).unwrap());
    assert!(!env.paths.store_dir().join("nested").exists());
}

#[test]
fn self_registration_preserves_extra_fields_for_same_command() {
    let (_tmp, env) = make_env();
    fs::create_dir_all(env.real_home.join(".claude")).unwrap();
    let command = env.home.join("icydog-desktop.exe");
    let file = env.home.join(".claude.json");
    let user = serde_json::json!({"mcpServers": {
        "icydog": {"command": command, "args": ["mcp"], "env": {"KEEP": "1"}}
    }}).to_string();
    fs::write(&file, &user).unwrap();
    assert_eq!(ops::register_self_mcp(&env, &command)[0].state, "conflict");
    assert_eq!(fs::read_to_string(&file).unwrap(), user);
    ops::restore_all(&env).unwrap();
    assert_eq!(fs::read_to_string(file).unwrap(), user);
}

#[test]
fn refresh_never_imports_abandoned_icedog_registration() {
    let (_tmp, env) = make_env();
    fs::create_dir_all(env.real_home.join(".claude")).unwrap();
    let path = env.home.join(".claude.json");
    let command = env.home.join("icedog/icedog-desktop.exe");
    let old = serde_json::json!({"command": command, "args":["mcp"]});
    let native = serde_json::json!({"mcpServers":{"icedog":old},"keep":42});
    fs::write(&path, native.to_string()).unwrap();
    let graph = ops::refresh_agents_with(&env, &offline).unwrap();
    assert!(!graph.packages.iter().any(|p| p.name == "icedog"));
    let restored: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    assert_eq!(restored["keep"], 42);
    assert_eq!(restored["mcpServers"], serde_json::json!({}));
    // No automatic removal of a live server or a user-edited entry.
    fs::create_dir_all(command.parent().unwrap()).unwrap();
    fs::write(&command, []).unwrap();
    fs::write(&path, native.to_string()).unwrap();
    ops::refresh_agents_with(&env, &offline).unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), native.to_string());
    fs::remove_file(command).unwrap();
    let mut edited = native.clone();
    edited["mcpServers"]["icedog"]["env"] = serde_json::json!({"KEEP":"1"});
    fs::write(&path, edited.to_string()).unwrap();
    ops::refresh_agents_with(&env, &offline).unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), edited.to_string());
}

#[test]
fn missing_absolute_mcp_executable_is_not_healthy() {
    let (_tmp, env) = make_env();
    fs::create_dir_all(env.real_home.join(".claude")).unwrap();
    let path = env.home.join(".claude.json");
    let command = env.home.join("gone.exe");
    let doc = serde_json::json!({"mcpServers":{"missing":{"command":command}}});
    fs::write(&path, doc.to_string()).unwrap();
    let graph = ops::refresh_agents_with(&env, &offline).unwrap();
    assert_eq!(graph.agents[0].status, "missing");
    assert!(
        ops::doctor(&env, false)
            .unwrap()
            .diagnostics
            .iter()
            .any(|item| item.message.contains("icydog-missing"))
    );
    fs::write(command, []).unwrap();
    assert_eq!(ops::get_graph(&env).unwrap().agents[0].status, "ok");
}

#[test]
fn upgrade_retires_v4_icedog_from_five_clients_once() {
    use icydog_core::{adapters, model::PackageSource, state, store};
    let (tmp, env) = make_env();
    let clients = [
        "kimi-code",
        "claude-code",
        "gemini-cli",
        "antigravity",
        "zcode",
    ];
    for root in [".kimi-code", ".claude", ".gemini/config", ".zcode"] {
        fs::create_dir_all(env.real_home.join(root)).unwrap();
    }
    fs::write(env.real_home.join(".gemini/init"), []).unwrap();
    let src = tmp.path().join("old");
    fs::create_dir(&src).unwrap();
    let cmd = tmp.path().join("icedog/icedog-desktop.exe");
    let text = format!(
        "command = {}\nargs = [\"mcp\"]\n",
        serde_json::to_string(&cmd).unwrap()
    );
    fs::write(src.join("mcp.toml"), text).unwrap();
    ops::import_package(&env, &src.to_string_lossy(), Some("icedog".into()), None).unwrap();
    for client in clients {
        ops::bind_agent_config(&env, &format!("{client}:global"), "icedog").unwrap();
        let file = adapters::global_mcp_config_path(&env, client).unwrap();
        assert!(fs::read_to_string(file).unwrap().contains("icydog-icedog"));
    }
    let mut v4 = ops::get_state(&env).unwrap();
    v4.schema_version = 4;
    v4.created_paths.clear();
    v4.packages.get_mut("icedog").unwrap().source = PackageSource::Local {
        path: store::path_string(&env.home.join(".kimi-code/mcp.json")),
    };
    state::save_state_to(&env.paths, &v4).unwrap();
    let exe = tmp.path().join("icydog/icydog-desktop.exe");
    ops::maintain_self_mcp(&env, &exe);
    let graph = ops::get_graph(&env).unwrap();
    assert!(!graph.packages.iter().any(|p| p.name == "icedog"));
    assert!(!graph.configs.iter().any(|c| c.name == "icedog"));
    for client in clients {
        let path = adapters::global_mcp_config_path(&env, client).unwrap();
        let raw = fs::read_to_string(path).unwrap();
        assert!(!raw.contains("icedog"), "{client}: {raw}");
        assert!(!raw.contains("icydog-desktop.exe"));
    }
    ops::refresh_agents_with(&env, &offline).unwrap();
    ops::prepare_uninstall(&env).unwrap();
    for client in clients {
        let path = adapters::global_mcp_config_path(&env, client).unwrap();
        let raw = fs::read_to_string(path).unwrap();
        assert!(
            !raw.contains("icedog") && !raw.contains("icydog"),
            "{client}: {raw}"
        );
    }
}

#[test]
fn uninstall_restores_originals_cleans_distributions_and_stays_clean() {
    use icydog_core::{state, store};
    let (tmp, env) = make_env();
    let original = env.home.join(".claude/skills/design");
    write_skill(&original, "design");
    fs::write(original.join("notes"), "my notes").unwrap();
    let file = env.home.join(".claude.json");
    let raw = serde_json::json!({"theme":"dark","mcpServers":{
        "local":{"command":"npx","args":["tool"],"env":{"SAMPLE":"keep"}},
        "icydog-user":{"command":"user-script"}
    }});
    fs::write(&file, raw.to_string()).unwrap();
    fs::create_dir_all(env.real_home.join(".claude")).unwrap();
    let project = tmp.path().join("中文项目");
    fs::create_dir_all(project.join(".git/info")).unwrap();
    let exclude = project.join(".git/info/exclude");
    fs::write(&exclude, "# user rule\n/dist\n").unwrap();
    let profile = env.real_home.join(".codex/config.toml");
    fs::create_dir_all(profile.parent().unwrap()).unwrap();
    let key = store::path_string(&project.canonicalize().unwrap());
    let trust = format!(
        "[projects.{}]\ntrust_level = \"trusted\"\n",
        serde_json::to_string(&key).unwrap()
    );
    fs::write(&profile, &trust).unwrap();
    let exe = tmp.path().join("icydog-desktop.exe");
    ops::ensure_self_mcp_package(&env, &exe).unwrap();
    ops::refresh_agents_with(&env, &offline).unwrap();
    assert!(fs::read_to_string(&file).unwrap().contains("icydog-local"));
    let src = tmp.path().join("added");
    write_mcp(&src, "added");
    ops::import_package(&env, &src.to_string_lossy(), Some("added".into()), None).unwrap();
    ops::bind_agent_config(&env, "claude-code:global", "added").unwrap();
    ops::bind_agent_config(&env, "codex:global", "design-default").unwrap();
    for cfg in ["icydog", "local", "added", "design-default"] {
        ops::connect_config_to_project(&env, cfg, &key).unwrap();
    }
    let config = project.join(".codex/config.toml");
    assert!(
        fs::read_to_string(&config)
            .unwrap()
            .contains("icydog-added")
    );
    assert!(project.join(".agents/skills/design/SKILL.md").is_file());
    assert!(fs::read_to_string(&exclude).unwrap().contains("# icydog:"));
    // Even after project trust is revoked, our own distributions must go.
    fs::write(&profile, trust.replace("trusted", "untrusted")).unwrap();
    ops::prepare_uninstall(&env).unwrap();
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&fs::read(&file).unwrap()).unwrap(),
        raw
    );
    assert!(!original.is_symlink());
    assert_eq!(
        fs::read_to_string(original.join("notes")).unwrap(),
        "my notes"
    );
    assert!(!env.home.join(".codex/skills/design").exists());
    assert!(!project.join(".agents").exists());
    assert!(!project.join(".codex").exists());
    assert_eq!(
        fs::read_to_string(&exclude).unwrap(),
        "# user rule\n/dist\n"
    );
    assert!(fs::read_to_string(&profile).unwrap().contains("untrusted"));
    let after = state::load_state_from(&env.paths).unwrap();
    assert!(after.uninstall_prepared);
    assert!(after.packages.is_empty() && after.configs.is_empty() && after.agents.is_empty());
    assert!(!env.paths.store_dir().exists());
    ops::prepare_uninstall(&env).unwrap();
    ops::maintain_self_mcp(&env, &exe);
    let graph = ops::get_graph(&env).unwrap();
    assert!(graph.packages.is_empty() && graph.configs.is_empty());
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&fs::read(&file).unwrap()).unwrap(),
        raw
    );
    let backups: Vec<_> = fs::read_dir(&env.paths.root)
        .unwrap()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with("uninstalled-"))
        .collect();
    assert_eq!(backups.len(), 1);
    assert!(backups[0].path().join("store/added/mcp.toml").is_file());
    assert!(
        backups[0]
            .path()
            .join("original-skills/claude-code/design/notes")
            .is_file()
    );
    ops::ensure_self_mcp_package(&env, &exe).unwrap();
    assert!(!ops::get_state(&env).unwrap().uninstall_prepared);
    assert_eq!(ops::get_graph(&env).unwrap().packages.len(), 1);
}

#[test]
fn uninstall_conflict_leaves_recovery_data_and_manual_edits_for_retry() {
    let (_tmp, env) = make_env();
    fs::create_dir_all(env.real_home.join(".claude")).unwrap();
    let file = env.home.join(".claude.json");
    let source = serde_json::json!({"mcpServers":{"local":{"command":"original"}}});
    fs::write(&file, source.to_string()).unwrap();
    ops::refresh_agents_with(&env, &offline).unwrap();
    let mut doc: serde_json::Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    doc["mcpServers"]["local"] = serde_json::json!({"command":"user"});
    fs::write(&file, doc.to_string()).unwrap();
    assert!(ops::prepare_uninstall(&env).is_err());
    ops::maintain_self_mcp(&env, &env.home.join("icydog-desktop.exe"));
    assert_eq!(fs::read_to_string(&file).unwrap(), doc.to_string());
    let state = ops::get_state(&env).unwrap();
    assert!(state.uninstall_prepared && !state.adopted_mcps.is_empty());
    assert!(env.paths.store_dir().join("local/mcp.toml").exists());
    doc["mcpServers"].as_object_mut().unwrap().remove("local");
    doc["mcpServers"]["icydog-local"]["command"] = "manual-edit".into();
    fs::write(&file, doc.to_string()).unwrap();
    ops::prepare_uninstall(&env).unwrap();
    let restored: serde_json::Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    assert_eq!(restored["mcpServers"]["local"]["command"], "original");
    assert_eq!(
        restored["mcpServers"]["icydog-local"]["command"],
        "manual-edit"
    );
}

#[test]
fn interrupted_archive_resumes_without_touching_clients_again() {
    use icydog_core::{model::State, state};
    let (_tmp, env) = make_env();
    let dest = env.paths.root.join("uninstalled-1234");
    fs::create_dir_all(&dest).unwrap();
    fs::write(dest.join("state.toml"), "schema_version = 4").unwrap();
    fs::create_dir_all(env.paths.store_dir()).unwrap();
    fs::write(env.paths.store_dir().join("snapshot"), "backup").unwrap();
    let marker = State {
        uninstall_prepared: true,
        pending_archive: Some(1234),
        ..Default::default()
    };
    state::save_state_to(&env.paths, &marker).unwrap();
    let file = env.home.join(".claude.json");
    fs::write(&file, "user edits after native cleanup").unwrap();
    ops::prepare_uninstall(&env).unwrap();
    assert_eq!(
        fs::read_to_string(dest.join("store/snapshot")).unwrap(),
        "backup"
    );
    assert_eq!(
        fs::read_to_string(file).unwrap(),
        "user edits after native cleanup"
    );
    assert!(
        state::load_state_from(&env.paths)
            .unwrap()
            .pending_archive
            .is_none()
    );
}

#[test]
fn uninstall_verifies_each_dsh_profile_independently() {
    // macOS temp paths can pass through /var -> /private/var. Use the
    // physical fixture root, just as the artifact ownership tests do.
    let tmp = tempfile::tempdir().unwrap();
    let root = icydog_core::store::path_string(&tmp.path().canonicalize().unwrap());
    let env = AdapterEnv::for_test(std::path::Path::new(&root));
    fs::create_dir_all(env.real_home.join(".dsh")).unwrap();
    let profile = |name: &str| {
        env.home
            .join(".dsh/profiles")
            .join(name)
            .join("cordis.patch.yml")
    };
    let exe = env.home.join("icydog-desktop.exe");
    ops::ensure_self_mcp_package(&env, &exe).unwrap();
    let web = profile("web");
    let desktop = profile("desktop");
    let template = fs::read_to_string(&desktop).unwrap();
    assert!(template.contains("icydog-desktop.exe"));
    let edited = template.replace("icydog-desktop.exe", "user-command.exe");
    fs::write(&desktop, &edited).unwrap();
    let acp = profile("acp");
    fs::create_dir_all(acp.parent().unwrap()).unwrap();
    fs::write(&acp, &template).unwrap();
    fs::write(&web, "[]\n").unwrap();
    ops::prepare_uninstall(&env).unwrap();
    assert_eq!(fs::read_to_string(&desktop).unwrap(), edited);
    assert!(
        !fs::read_to_string(&acp)
            .unwrap()
            .contains("icydog-desktop.exe")
    );
    assert!(!web.exists());
}
