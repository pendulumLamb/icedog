use icedog_core::adapters::AdapterEnv;
use icedog_core::error::{CoreError, Result};
use icedog_core::ops;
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

#[test]
fn local_skill_and_mcp_full_flow() {
    let (tmp, env) = make_env();
    let skill_src = tmp.path().join("src-skill");
    write_skill(&skill_src, "demo");
    let mcp_src = tmp.path().join("src-mcp");
    write_mcp(&mcp_src, "demo-mcp");
    let project = tmp.path().join("project");
    fs::create_dir_all(&project).unwrap();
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
        icedog_core::adapters::CLIENT_ALL,
        icedog_core::store::path_string(&project.canonicalize().unwrap())
    );
    ops::create_config(&env, "demo-skill", "demo").unwrap();
    ops::create_config(&env, "demo-mcp", "demo-mcp").unwrap();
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
    assert_eq!(servers["icedog-demo-mcp"]["command"], "echo");
    assert_eq!(servers["icedog-demo-mcp"]["args"][0], "hello");

    // Binding a second config for the same package is rejected.
    ops::create_config(&env, "demo-skill-2", "demo").unwrap();
    assert!(ops::bind_agent_config(&env, &agent_id, "demo-skill-2").is_err());

    // Deleting referenced config/package is rejected.
    assert!(ops::delete_config(&env, "demo-skill").is_err());
    assert!(ops::delete_package(&env, "demo").is_err());

    // Disabling cleans managed artifacts while preserving unmanaged entries.
    ops::set_config_enabled(&env, "demo-skill", false).unwrap();
    ops::set_config_enabled(&env, "demo-mcp", false).unwrap();
    assert!(!link.exists());
    let mcp_doc: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(project.join(".mcp.json")).unwrap()).unwrap();
    let servers = mcp_doc["mcpServers"].as_object().unwrap();
    assert!(servers.contains_key("other"));
    assert!(!servers.contains_key("icedog-demo-mcp"));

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
        icedog_core::adapters::CLIENT_ALL,
        icedog_core::store::path_string(&project.canonicalize().unwrap())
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
        icedog_core::adapters::CLIENT_ALL,
        icedog_core::store::path_string(&project.canonicalize().unwrap())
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
    ops::add_project_agent(&env, &project.to_string_lossy()).unwrap();
    let agent_id = format!(
        "{}:project:{}",
        icedog_core::adapters::CLIENT_ALL,
        icedog_core::store::path_string(&project.canonicalize().unwrap())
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
        .any(|p| p.name == "my-skill" && p.kind == icedog_core::model::PackageKind::Skill));
    assert!(graph
        .packages
        .iter()
        .any(|p| p.name == "tavily" && p.kind == icedog_core::model::PackageKind::Mcp));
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
    // The MCP entry now lives under its icedog- key; user data stays.
    let doc: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&claude_json).unwrap()).unwrap();
    assert!(doc["mcpServers"].get("tavily").is_none());
    assert_eq!(doc["mcpServers"]["icedog-tavily"]["command"], "npx");
    assert_eq!(doc["mcpServers"]["icedog-tavily"]["env"]["TAVILY_API_KEY"], "x");
    assert_eq!(doc["otherKey"], true);

    // A second refresh adopts nothing new.
    let again = ops::refresh_agents_with(&env, &offline).unwrap();
    assert_eq!(again.packages.len(), graph.packages.len());
    assert_eq!(again.configs.len(), graph.configs.len());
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
        .find(|p| p.name == "demo" && p.kind == icedog_core::model::PackageKind::Mcp)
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
    let command = std::path::Path::new("C:/Program Files/icedog/icedog-desktop.exe");

    let statuses = ops::register_self_mcp(&env, command);
    assert_eq!(statuses.len(), 2);
    assert!(statuses.iter().all(|item| item.state == "ok"));

    let graph = ops::get_graph(&env).unwrap();
    let pkg = graph
        .packages
        .iter()
        .find(|p| p.name == "icedog")
        .expect("self package created in store");
    assert_eq!(pkg.kind, icedog_core::model::PackageKind::Mcp);
    assert_eq!(graph.configs.len(), 1);
    assert_eq!(graph.configs[0].name, "icedog-default");
    assert_eq!(graph.configs[0].package, "icedog");
    for id in ["agent:claude-code:global", "agent:kimi-code:global"] {
        let agent = graph.agents.iter().find(|a| a.id == id).unwrap();
        assert_eq!(agent.configs, vec!["icedog-default"]);
        assert_eq!(agent.status, "ok");
    }
    let manifest =
        icedog_core::store::mcp_manifest(&env.paths.store_dir().join("icedog")).unwrap();
    assert_eq!(
        manifest["command"],
        "C:/Program Files/icedog/icedog-desktop.exe"
    );
    assert_eq!(manifest["args"][0], "mcp");

    let doc: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&claude_json).unwrap()).unwrap();
    assert_eq!(
        doc["mcpServers"]["icedog"]["command"],
        "C:/Program Files/icedog/icedog-desktop.exe"
    );
    assert_eq!(doc["mcpServers"]["icedog"]["args"][0], "mcp");
    assert_eq!(doc["mcpServers"]["tavily"]["command"], "npx");
    assert_eq!(doc["otherKey"], true);
    let kimi_json = env.home.join(".kimi-code").join("mcp.json");
    let kimi_doc: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&kimi_json).unwrap()).unwrap();
    assert_eq!(kimi_doc["mcpServers"]["icedog"]["args"][0], "mcp");

    let before = fs::read_to_string(&claude_json).unwrap();
    let again = ops::register_self_mcp(&env, command);
    assert!(again.iter().all(|item| item.state == "ok"));
    assert_eq!(fs::read_to_string(&claude_json).unwrap(), before);
    let graph = ops::get_graph(&env).unwrap();
    assert_eq!(graph.configs.len(), 1);
    assert_eq!(graph.packages.iter().filter(|p| p.name == "icedog").count(), 1);
    let claude = graph
        .agents
        .iter()
        .find(|a| a.id == "agent:claude-code:global")
        .unwrap();
    assert_eq!(claude.configs, vec!["icedog-default"]);

    // A new executable path updates the managed entry in bound agents.
    let other = std::path::Path::new("D:/other/icedog-desktop.exe");
    let statuses = ops::register_self_mcp(&env, other);
    assert!(statuses.iter().all(|item| item.state == "ok"));
    let doc: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&claude_json).unwrap()).unwrap();
    assert_eq!(
        doc["mcpServers"]["icedog"]["command"],
        "D:/other/icedog-desktop.exe"
    );
}

#[test]
fn register_self_mcp_leaves_conflicting_entry_unmanaged() {
    let (_tmp, env) = make_env();
    fs::create_dir_all(env.real_home.join(".claude")).unwrap();
    fs::create_dir_all(env.real_home.join(".kimi-code")).unwrap();
    fs::create_dir_all(env.home.join(".kimi-code")).unwrap();
    let claude_json = env.home.join(".claude.json");
    let raw = r#"{"mcpServers":{"icedog":{"command":"C:/custom/icedog.exe","args":["mcp"]}}}"#;
    fs::write(&claude_json, raw).unwrap();
    let command = std::path::Path::new("C:/Program Files/icedog/icedog-desktop.exe");

    let statuses = ops::register_self_mcp(&env, command);
    let claude = statuses
        .iter()
        .find(|item| item.client == "claude-code")
        .unwrap();
    assert_eq!(claude.state, "conflict");
    assert_eq!(
        claude.message.as_deref(),
        Some("command: C:/custom/icedog.exe")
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
    assert_eq!(kimi_agent.configs, vec!["icedog-default"]);
}

#[test]
fn self_mcp_entry_follows_config_lifecycle() {
    let (_tmp, env) = make_env();
    fs::create_dir_all(env.real_home.join(".claude")).unwrap();
    let claude_json = env.home.join(".claude.json");
    let command = std::path::Path::new("C:/icedog/icedog-desktop.exe");
    ops::register_self_mcp(&env, command);
    let doc: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&claude_json).unwrap()).unwrap();
    assert_eq!(doc["mcpServers"]["icedog"]["command"], "C:/icedog/icedog-desktop.exe");

    // Disabling removes the managed entry; re-enabling restores it.
    ops::set_config_enabled(&env, "icedog-default", false).unwrap();
    let doc: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&claude_json).unwrap()).unwrap();
    assert!(doc["mcpServers"].get("icedog").is_none());
    ops::set_config_enabled(&env, "icedog-default", true).unwrap();
    let doc: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&claude_json).unwrap()).unwrap();
    assert_eq!(doc["mcpServers"]["icedog"]["command"], "C:/icedog/icedog-desktop.exe");

    // Unbinding removes the entry from that agent.
    ops::unbind_agent_config(&env, "claude-code:global", "icedog-default").unwrap();
    let doc: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&claude_json).unwrap()).unwrap();
    assert!(doc["mcpServers"].get("icedog").is_none());
    let graph = ops::get_graph(&env).unwrap();
    let agent = graph
        .agents
        .iter()
        .find(|a| a.id == "agent:claude-code:global")
        .unwrap();
    assert!(agent.configs.is_empty());
}

#[test]
fn importing_package_named_icedog_is_rejected() {
    let (tmp, env) = make_env();
    let mcp_src = tmp.path().join("src-mcp");
    write_mcp(&mcp_src, "icedog");
    let err = ops::import_package(
        &env,
        &mcp_src.to_string_lossy(),
        Some("icedog".to_string()),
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
        r#"{"mcpServers":{"icedog":{"command":"C:/icedog/icedog-desktop.exe","args":["mcp"]},"other":{"command":"npx","args":["other-mcp"]}}}"#,
    )
    .unwrap();

    let graph = ops::refresh_agents_with(&env, &offline).unwrap();
    assert!(!graph.packages.iter().any(|p| p.name == "icedog"));
    assert!(graph.packages.iter().any(|p| p.name == "other"));
    let doc: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&claude_json).unwrap()).unwrap();
    assert_eq!(
        doc["mcpServers"]["icedog"]["command"],
        "C:/icedog/icedog-desktop.exe"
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
    ops::add_project_agent(&env, &project.to_string_lossy()).unwrap();
    let agent_id = format!(
        "{}:project:{}",
        icedog_core::adapters::CLIENT_ALL,
        icedog_core::store::path_string(&project.canonicalize().unwrap())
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
    ops::add_project_agent(&env, &project.to_string_lossy()).unwrap();
    let agent_id = format!(
        "{}:project:{}",
        icedog_core::adapters::CLIENT_ALL,
        icedog_core::store::path_string(&project.canonicalize().unwrap())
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
    assert_eq!(pkg.kind, icedog_core::model::PackageKind::Skill);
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
    use icedog_core::store::{command_package_name, command_repo, command_tokens};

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
    let graph = ops::get_graph(&env).unwrap();
    assert_eq!(graph.packages.len(), 1);
    let pkg = &graph.packages[0];
    assert_eq!(pkg.name, "tavily-mcp");
    assert_eq!(pkg.kind, icedog_core::model::PackageKind::Mcp);
    let manifest =
        icedog_core::store::mcp_manifest(&env.paths.store_dir().join("tavily-mcp")).unwrap();
    assert_eq!(manifest["command"], "npx");
    assert_eq!(manifest["args"][0], "-y");
    assert_eq!(manifest["args"][1], "tavily-mcp@latest");
    // Importing an MCP package creates a default config ready to bind.
    assert_eq!(graph.configs.len(), 1);
    assert_eq!(graph.configs[0].name, "tavily-mcp-default");
    assert_eq!(graph.configs[0].package, "tavily-mcp");
    assert!(graph.configs[0].enabled);

    // Re-importing (updating) does not create a second config.
    ops::import_package(&env, "npx -y tavily-mcp@latest", None, None).unwrap();
    assert_eq!(ops::get_graph(&env).unwrap().configs.len(), 1);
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
    assert_eq!(pkg.kind, icedog_core::model::PackageKind::Mcp);
    assert_eq!(pkg.name, "tavily-mcp");
    let manifest =
        icedog_core::store::mcp_manifest(&env.paths.store_dir().join("tavily-mcp")).unwrap();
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
    assert_eq!(pkg.kind, icedog_core::model::PackageKind::Mcp);
    assert_eq!(pkg.name, "demo-mcp-server");
    let manifest =
        icedog_core::store::mcp_manifest(&env.paths.store_dir().join("demo-mcp-server")).unwrap();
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
    ops::add_project_agent(&env, &project.to_string_lossy()).unwrap();
    let agent_id = format!(
        "{}:project:{}",
        icedog_core::adapters::CLIENT_ALL,
        icedog_core::store::path_string(&project.canonicalize().unwrap())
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
    ops::add_project_agent(&env, &project.to_string_lossy()).unwrap();
    let agent_id = format!(
        "{}:project:{}",
        icedog_core::adapters::CLIENT_ALL,
        icedog_core::store::path_string(&project.canonicalize().unwrap())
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
    ops::add_project_agent(&env, &project.to_string_lossy()).unwrap();
    let agent_id = format!(
        "{}:project:{}",
        icedog_core::adapters::CLIENT_ALL,
        icedog_core::store::path_string(&project.canonicalize().unwrap())
    );
    ops::create_config(&env, "cfg", "demo-mcp").unwrap();
    ops::bind_agent_config(&env, &agent_id, "cfg").unwrap();

    let mcp_file = project.join(".mcp.json");
    let compact = r#"{"mcpServers":{"other":{"url":"https://example.com"},"icedog-demo-mcp":{"command":"echo","args":["hello"]}}}"#;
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
    ops::add_project_agent(&env, &project.to_string_lossy()).unwrap();
    let agent_id = format!(
        "{}:project:{}",
        icedog_core::adapters::CLIENT_ALL,
        icedog_core::store::path_string(&project.canonicalize().unwrap())
    );
    ops::create_config(&env, "cfg", "demo-mcp").unwrap();
    ops::bind_agent_config(&env, &agent_id, "cfg").unwrap();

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
    use icedog_core::store::{parse_source, validate_package_name};

    assert!(parse_source("D:/definitely-missing-icedog-dir", None).is_err());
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
    let snapshot =
        ops::connect_config_to_project(&env, "demo-default", &project.to_string_lossy()).unwrap();
    let target = icedog_core::store::path_string(&project.canonicalize().unwrap());
    assert_eq!(snapshot.agents.len(), 1);
    let agent = &snapshot.agents[0];
    assert_eq!(agent.id, format!("agent:*:project:{target}"));
    assert_eq!(agent.client, "*");
    assert_eq!(agent.scope, icedog_core::model::AgentScope::Project);
    assert_eq!(agent.configs, vec!["demo-default".to_string()]);
    assert_eq!(agent.status, "ok");
    assert!(project.join(".claude").join("skills").join("demo").exists());
    assert!(project.join(".kimi-code").join("skills").join("demo").exists());
    assert!(!project.join(".icedog").exists());

    // Connecting the same config to the same project again is a no-op.
    let snapshot =
        ops::connect_config_to_project(&env, "demo-default", &project.to_string_lossy()).unwrap();
    assert_eq!(snapshot.agents.len(), 1);
    assert_eq!(snapshot.agents[0].configs, vec!["demo-default".to_string()]);

    // A second config of the same package cannot be connected to the same project.
    ops::create_config(&env, "demo-second", "demo").unwrap();
    assert!(
        ops::connect_config_to_project(&env, "demo-second", &project.to_string_lossy()).is_err()
    );
    let graph = ops::get_graph(&env).unwrap();
    assert_eq!(graph.agents.len(), 1);
    assert_eq!(graph.agents[0].configs, vec!["demo-default".to_string()]);

    // Missing project directory fails without creating an agent.
    let missing = tmp.path().join("missing");
    assert!(
        ops::connect_config_to_project(&env, "demo-second", &missing.to_string_lossy()).is_err()
    );
    assert_eq!(ops::get_graph(&env).unwrap().agents.len(), 1);

    // An existing project agent is reused rather than duplicated.
    let project2 = tmp.path().join("project2");
    fs::create_dir_all(&project2).unwrap();
    ops::add_project_agent(&env, &project2.to_string_lossy()).unwrap();
    let snapshot =
        ops::connect_config_to_project(&env, "demo-default", &project2.to_string_lossy()).unwrap();
    let target2 = icedog_core::store::path_string(&project2.canonicalize().unwrap());
    assert_eq!(snapshot.agents.len(), 2);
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
    let target = icedog_core::store::path_string(&project.canonicalize().unwrap());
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
    assert_eq!(graph.agents.len(), 1);
    let agent = &graph.agents[0];
    assert_eq!(agent.id, format!("agent:*:project:{target}"));
    assert_eq!(agent.configs, vec!["demo-default".to_string()]);

    let report = ops::apply_all(&env).unwrap();
    assert!(report.errors.is_empty());
    assert!(project.join(".claude").join("skills").join("demo").exists());
    assert!(project.join(".kimi-code").join("skills").join("demo").exists());
    let graph = ops::get_graph(&env).unwrap();
    assert_eq!(graph.agents[0].status, "ok");

    let saved = fs::read_to_string(env.paths.state_file()).unwrap();
    assert!(saved.contains("schema_version = 3"));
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
    assert_eq!(graph.configs[0].name, "tavily-default");
    for id in ["agent:claude-code:global", "agent:kimi-code:global"] {
        let agent = graph.agents.iter().find(|a| a.id == id).unwrap();
        assert_eq!(agent.configs, vec!["tavily-default"]);
        assert_eq!(agent.status, "ok");
    }
    for path in [&claude_json, &kimi_json] {
        let doc: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap();
        assert!(doc["mcpServers"].get("tavily").is_none());
        assert_eq!(doc["mcpServers"]["icedog-tavily"]["command"], "npx");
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
    assert_eq!(kimi_doc["mcpServers"]["icedog-tavily"]["command"], "uvx");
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
    let graph = ops::bind_agent_config(&env, "claude-code:global", "demo-mcp-default").unwrap();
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
    let graph = ops::set_config_enabled(&env, "demo-mcp-default", true).unwrap();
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
    ops::connect_config_to_project(&env, "demo-mcp-default", &project.to_string_lossy()).unwrap();
    assert!(project.join(".mcp.json").is_file());

    fs::remove_dir_all(&project).unwrap();
    let graph = ops::set_config_enabled(&env, "demo-mcp-default", true).unwrap();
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
        icedog_core::store::path_string(&project.canonicalize().unwrap())
    );
    assert_eq!(
        ops::agent_write_dir(&env, "claude-code:global").unwrap(),
        icedog_core::store::path_string(&env.home.join(".claude"))
    );
    assert_eq!(
        ops::agent_write_dir(&env, "kimi-code:global").unwrap(),
        icedog_core::store::path_string(&env.home.join(".kimi-code"))
    );
    let claude_node = graph
        .agents
        .iter()
        .find(|a| a.id == "agent:claude-code:global")
        .unwrap();
    assert_eq!(
        claude_node.write_target.as_deref(),
        Some(icedog_core::store::path_string(&env.home.join(".claude")).as_str())
    );
    let project_node = graph
        .agents
        .iter()
        .find(|a| a.id == format!("agent:{project_agent_id}"))
        .unwrap();
    assert_eq!(
        project_node.write_target.as_deref(),
        Some(icedog_core::store::path_string(&project.canonicalize().unwrap()).as_str())
    );
    assert!(ops::agent_write_dir(&env, "missing:global").is_err());

    // A deleted project directory errors instead of being recreated.
    fs::remove_dir_all(&project).unwrap();
    assert!(ops::agent_write_dir(&env, &project_agent_id).is_err());
}
