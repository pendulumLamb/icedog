use icedog_core::adapters::AdapterEnv;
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
    ops::add_project_agent(&env, "claude-code", &project.to_string_lossy()).unwrap();
    let agent_id = format!(
        "claude-code:project:{}",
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
    ops::add_project_agent(&env, "claude-code", &project.to_string_lossy()).unwrap();
    let agent_id = format!(
        "claude-code:project:{}",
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
    ops::add_project_agent(&env, "claude-code", &project.to_string_lossy()).unwrap();
    let agent_id = format!(
        "claude-code:project:{}",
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
    ops::add_project_agent(&env, "claude-code", &project.to_string_lossy()).unwrap();
    let agent_id = format!(
        "claude-code:project:{}",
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
    ops::add_project_agent(&env, "claude-code", &project.to_string_lossy()).unwrap();
    let agent_id = format!(
        "claude-code:project:{}",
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
    ops::add_project_agent(&env, "claude-code", &project.to_string_lossy()).unwrap();
    let agent_id = format!(
        "claude-code:project:{}",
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
    ops::add_project_agent(&env, "claude-code", &project.to_string_lossy()).unwrap();
    let agent_id = format!(
        "claude-code:project:{}",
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
    assert_eq!(agent.status, "conflict");
    assert!(agent
        .message
        .as_deref()
        .unwrap_or_default()
        .contains("project directory not found"));

    let report = ops::apply_all(&env).unwrap();
    assert_eq!(report.errors.len(), 1);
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
    ops::add_project_agent(&env, "claude-code", &project.to_string_lossy()).unwrap();
    let agent_id = format!(
        "claude-code:project:{}",
        icedog_core::store::path_string(&project.canonicalize().unwrap())
    );
    ops::create_config(&env, "cfg", "demo").unwrap();
    ops::bind_agent_config(&env, &agent_id, "cfg").unwrap();

    let exclude = project.join(".git/info/exclude");
    let entry = "/.claude/skills/demo";
    let text = fs::read_to_string(&exclude).unwrap();
    assert!(text.contains("# local ignores"));
    assert_eq!(text.lines().filter(|line| line.trim() == entry).count(), 1);

    ops::set_config_enabled(&env, "cfg", false).unwrap();
    let text = fs::read_to_string(&exclude).unwrap();
    assert!(text.contains("# local ignores"));
    assert!(!text.lines().any(|line| line.trim() == entry));

    ops::set_config_enabled(&env, "cfg", true).unwrap();
    let text = fs::read_to_string(&exclude).unwrap();
    assert_eq!(text.lines().filter(|line| line.trim() == entry).count(), 1);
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
    ops::add_project_agent(&env, "claude-code", &project.to_string_lossy()).unwrap();
    let agent_id = format!(
        "claude-code:project:{}",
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
    ops::add_project_agent(&env, "claude-code", &project.to_string_lossy()).unwrap();
    let agent_id = format!(
        "claude-code:project:{}",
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
