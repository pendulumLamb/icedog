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
fn groups_referenced_sibling_skills_into_one_bundle() {
    let (tmp, env) = make_env();
    let skills_root = tmp.path().join("skills");
    let branch = skills_root.join("apifox-branch");
    let cli = skills_root.join("apifox-cli");
    let test_case = skills_root.join("apifox-test-case");
    let other = skills_root.join("unrelated-skill");
    write_skill(&branch, "apifox-branch");
    fs::write(
        branch.join("SKILL.md"),
        "---\nname: apifox-branch\n---\n\n先阅读 `../apifox-cli/SKILL.md`。\n",
    )
    .unwrap();
    write_skill(&cli, "apifox-cli");
    write_skill(&test_case, "apifox-test-case");
    fs::write(
        test_case.join("SKILL.md"),
        "---\nname: apifox-test-case\n---\n\n参考 `../apifox-cli/SKILL.md`。\n",
    )
    .unwrap();
    write_skill(&other, "unrelated-skill");

    let first = ops::import_package(&env, &branch.to_string_lossy(), None, None).unwrap();
    assert!(first.already_imported_into.is_none());
    assert!(!first.updated);
    let duplicate = ops::import_package(&env, &test_case.to_string_lossy(), None, None).unwrap();
    assert_eq!(duplicate.already_imported_into.as_deref(), Some("apifox"));
    let graph = ops::get_graph(&env).unwrap();
    assert_eq!(graph.packages.len(), 1);
    let pkg = &graph.packages[0];
    assert_eq!(pkg.name, "apifox");
    assert_eq!(pkg.kind, icedog_core::model::PackageKind::Skill);
    assert_eq!(
        pkg.skill_names,
        vec!["apifox-branch", "apifox-cli", "apifox-test-case"]
    );
    let snapshot = env.paths.store_dir().join("apifox");
    assert!(snapshot.join("apifox-branch").join("SKILL.md").is_file());
    assert!(snapshot.join("apifox-cli").join("SKILL.md").is_file());
    assert!(!snapshot.join("unrelated-skill").exists());

    let project = tmp.path().join("project");
    fs::create_dir_all(&project).unwrap();
    ops::add_project_agent(&env, "claude-code", &project.to_string_lossy()).unwrap();
    let agent_id = format!(
        "claude-code:project:{}",
        icedog_core::store::path_string(&project.canonicalize().unwrap())
    );
    ops::create_config(&env, "apifox-cfg", "apifox").unwrap();
    ops::bind_agent_config(&env, &agent_id, "apifox-cfg").unwrap();
    let skills_dir = project.join(".claude").join("skills");
    for name in ["apifox-branch", "apifox-cli", "apifox-test-case"] {
        assert!(skills_dir.join(name).join("SKILL.md").is_file());
    }
    assert!(!skills_dir.join("unrelated-skill").exists());

    ops::set_config_enabled(&env, "apifox-cfg", false).unwrap();
    for name in ["apifox-branch", "apifox-cli", "apifox-test-case"] {
        assert!(!skills_dir.join(name).exists());
    }
    ops::set_config_enabled(&env, "apifox-cfg", true).unwrap();
    assert!(skills_dir.join("apifox-cli").join("SKILL.md").is_file());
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
