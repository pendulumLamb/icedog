use crate::adapters::AdapterEnv;
use crate::error::{CoreError, Result};
use crate::store;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::OnceLock;

/// Fetches a URL and returns the response body. Injected so tests can run offline.
pub type Fetch<'a> = &'a dyn Fn(&str) -> Result<String>;

/// Where an adopted skill group came from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GroupSource {
    /// GitHub repository `owner/repo` and the subpath that holds the skills.
    Repo { repo: String, path: String },
    /// No repository found; the local directory is kept as the source.
    Local,
}

#[derive(Debug, Clone)]
pub struct SkillGroup {
    pub package_name: String,
    pub source: GroupSource,
    /// `(skill name, original directory)`.
    pub items: Vec<(String, PathBuf)>,
}

/// 用系统 curl 只读查询 GitHub / npm / PyPI；缺少 curl 或网络失败时返回 Err，
/// 调用方会把失败当作“查不到来源”，不会中断接管。
pub fn curl_get(url: &str) -> Result<String> {
    let mut cmd = crate::process::background("curl");
    cmd.arg("-fsSL")
        .arg("-m")
        .arg("15")
        .arg("-H")
        .arg("User-Agent: icydog")
        .arg("-H")
        .arg("Accept: application/vnd.github+json");
    if url.starts_with("https://api.github.com/")
        && let Some(token) = github_token()
    {
        cmd.arg("-H")
            .arg(format!("Authorization: Bearer {}", token.trim()));
    }
    cmd.arg(url);
    let output = cmd
        .output()
        .map_err(|err| CoreError::msg(format!("failed to run curl: {err}")))?;
    if !output.status.success() {
        return Err(CoreError::msg(format!(
            "GET {url} failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        )));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

/// GitHub token from `GITHUB_TOKEN`, falling back to a logged-in `gh` CLI so
/// repository search is not cut off by the unauthenticated rate limit.
fn github_token() -> Option<String> {
    if let Some(token) = std::env::var("GITHUB_TOKEN")
        .ok()
        .filter(|value| !value.trim().is_empty())
    {
        return Some(token);
    }
    static GH_TOKEN: OnceLock<Option<String>> = OnceLock::new();
    GH_TOKEN
        .get_or_init(|| {
            let output = crate::process::background("gh")
                .env("GH_PROMPT_DISABLED", "1")
                .args(["auth", "token"])
                .output()
                .ok()?;
            if !output.status.success() {
                return None;
            }
            let token = String::from_utf8_lossy(&output.stdout).trim().to_string();
            (!token.is_empty()).then_some(token)
        })
        .clone()
}

/// 把未托管的 skill 目录按来源仓库归类成包：优先读 skills CLI 的 lock 文件，
/// 其次 GitHub 搜索，最后按共同名称前缀兜底；未归类的每个 skill 单独成包。
pub fn classify_skills(
    env: &AdapterEnv,
    candidates: Vec<(String, PathBuf)>,
    fetch: Fetch,
) -> Vec<SkillGroup> {
    let lock = read_lock_file(env);
    let mut remaining: BTreeMap<String, PathBuf> = candidates.into_iter().collect();
    let mut groups: Vec<SkillGroup> = Vec::new();

    let mut lock_repos: BTreeMap<String, Vec<(String, PathBuf, String)>> = BTreeMap::new();
    let mut lock_well_known: BTreeMap<String, Vec<(String, PathBuf)>> = BTreeMap::new();
    let names: Vec<String> = remaining.keys().cloned().collect();
    for name in names {
        let Some(entry) = lock.get(&name) else {
            continue;
        };
        let path = remaining[&name].clone();
        if let Some(repo) = &entry.repo {
            remaining.remove(&name);
            let parent = entry
                .skill_path
                .as_deref()
                .map(parent_dir_of)
                .unwrap_or_else(|| ".".to_string());
            lock_repos
                .entry(repo.clone())
                .or_default()
                .push((name, path, parent));
        } else if let Some(host) = &entry.well_known {
            remaining.remove(&name);
            lock_well_known
                .entry(host.clone())
                .or_default()
                .push((name, path));
        }
    }

    for (repo, items) in lock_repos {
        let parents: Vec<String> = items.iter().map(|(_, _, parent)| parent.clone()).collect();
        let path = common_parent(&parents);
        let package_name = if items.len() == 1 {
            items[0].0.clone()
        } else {
            repo_package_name(&repo)
        };
        groups.push(SkillGroup {
            package_name,
            source: GroupSource::Repo { repo, path },
            items: items.into_iter().map(|(name, dir, _)| (name, dir)).collect(),
        });
    }

    for (host, items) in lock_well_known {
        let package_name = if items.len() == 1 {
            items[0].0.clone()
        } else {
            common_prefix(&items)
                .map(|prefix| store::sanitize_id(&prefix))
                .unwrap_or_else(|| store::sanitize_id(&host))
        };
        groups.push(SkillGroup {
            package_name,
            source: GroupSource::Local,
            items,
        });
    }

    let (discovered, remaining) = discover_repos(remaining, fetch);
    groups.extend(discovered);
    groups.extend(prefix_groups(remaining));
    groups
}

/// Look up the GitHub repository of an MCP server entry from the npm / PyPI
/// metadata of its launch command. Returns `owner/repo` when found.
pub fn lookup_mcp_repo(entry: &Value, fetch: Fetch) -> Option<String> {
    let command = entry.get("command").and_then(Value::as_str)?;
    let args: Vec<&str> = entry
        .get("args")
        .and_then(Value::as_array)
        .map(|arr| arr.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    let program = command
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(command)
        .to_ascii_lowercase();
    let program = program
        .trim_end_matches(".exe")
        .trim_end_matches(".cmd");
    if matches!(program, "npx" | "npm" | "pnpm" | "bunx" | "bun" | "yarn") {
        let spec = first_package_arg(&args, &["exec", "dlx", "x", "run"])?;
        let package = strip_npm_version(&spec);
        let body = fetch(&format!(
            "https://registry.npmjs.org/{}",
            urlencode(&package)
        ))
        .ok()?;
        let doc: Value = serde_json::from_str(&body).ok()?;
        let repository = doc.get("repository");
        if let Some(url) = repository
            .and_then(|value| value.get("url").and_then(Value::as_str))
            .or_else(|| repository.and_then(Value::as_str))
            && let Some(repo) = github_repo(url)
        {
            return Some(repo);
        }
        doc.get("homepage")
            .and_then(Value::as_str)
            .and_then(github_repo)
    } else if matches!(program, "uvx" | "pipx" | "uv" | "python" | "python3") {
        let spec = first_package_arg(&args, &["tool", "run", "x"])?;
        let package = strip_pypi_version(&spec);
        if package.is_empty()
            || package.starts_with("http")
            || package.starts_with("git+")
            || package.contains('/')
            || package.contains('\\')
        {
            return None;
        }
        let body = fetch(&format!(
            "https://pypi.org/pypi/{}/json",
            urlencode(&package)
        ))
        .ok()?;
        let doc: Value = serde_json::from_str(&body).ok()?;
        let info = doc.get("info")?;
        let mut urls: Vec<String> = Vec::new();
        if let Some(project_urls) = info.get("project_urls").and_then(Value::as_object) {
            for key in ["Source", "Source Code", "Repository", "Code", "Homepage", "Home"] {
                if let Some(value) = project_urls
                    .iter()
                    .find(|(name, _)| name.eq_ignore_ascii_case(key))
                    .and_then(|(_, value)| value.as_str())
                {
                    urls.push(value.to_string());
                }
            }
            urls.extend(
                project_urls
                    .values()
                    .filter_map(Value::as_str)
                    .map(str::to_string),
            );
        }
        if let Some(home) = info.get("home_page").and_then(Value::as_str) {
            urls.push(home.to_string());
        }
        urls.iter().find_map(|url| github_repo(url))
    } else {
        None
    }
}

struct LockEntry {
    repo: Option<String>,
    skill_path: Option<String>,
    well_known: Option<String>,
}

fn read_lock_file(env: &AdapterEnv) -> BTreeMap<String, LockEntry> {
    let path = env.real_home.join(".agents").join(".skill-lock.json");
    let Ok(text) = std::fs::read_to_string(path) else {
        return BTreeMap::new();
    };
    let Ok(doc) = serde_json::from_str::<Value>(&text) else {
        return BTreeMap::new();
    };
    let Some(skills) = doc.get("skills").and_then(Value::as_object) else {
        return BTreeMap::new();
    };
    let mut out = BTreeMap::new();
    for (name, entry) in skills {
        let source_type = entry
            .get("sourceType")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let source = entry.get("source").and_then(Value::as_str).unwrap_or("");
        let source_url = entry
            .get("sourceUrl")
            .and_then(Value::as_str)
            .unwrap_or("");
        let source_base = entry
            .get("sourceBaseUrl")
            .and_then(Value::as_str)
            .unwrap_or("");
        let skill_path = entry
            .get("skillPath")
            .and_then(Value::as_str)
            .map(str::to_string);
        let (repo, well_known) = match source_type {
            "github" => (
                github_repo(source).or_else(|| github_repo(source_url)),
                None,
            ),
            "git" => (
                github_repo(source_url).or_else(|| github_repo(source)),
                None,
            ),
            "well-known" => {
                let host = if !source_base.is_empty() {
                    source_base
                } else {
                    source
                };
                (
                    None,
                    (!host.is_empty()).then(|| host.to_string()),
                )
            }
            _ => (
                github_repo(source).or_else(|| github_repo(source_url)),
                None,
            ),
        };
        if repo.is_none() && well_known.is_none() {
            continue;
        }
        out.insert(
            name.clone(),
            LockEntry {
                repo,
                skill_path,
                well_known,
            },
        );
    }
    out
}

/// Search GitHub for repositories that contain unresolved skill directories.
fn discover_repos(
    mut remaining: BTreeMap<String, PathBuf>,
    fetch: Fetch,
) -> (Vec<SkillGroup>, BTreeMap<String, PathBuf>) {
    let mut groups = Vec::new();
    let mut tree_cache: BTreeMap<String, Option<Vec<String>>> = BTreeMap::new();
    let mut names: Vec<String> = remaining.keys().cloned().collect();
    // Most specific names first: one hit on `ui-ux-pro-max` groups the whole
    // family and saves the other searches and tree requests.
    names.sort_by(|a, b| {
        let rank = |name: &str| {
            (
                name.matches(['-', '_']).count(),
                name.len(),
            )
        };
        rank(b).cmp(&rank(a)).then(a.cmp(b))
    });
    'queries: for query_name in names {
        if !remaining.contains_key(&query_name) {
            continue;
        }
        let Ok(body) = fetch(&format!(
            "https://api.github.com/search/repositories?q={}&per_page=3",
            urlencode(&query_name)
        )) else {
            break;
        };
        let Ok(doc) = serde_json::from_str::<Value>(&body) else {
            continue;
        };
        let Some(items) = doc.get("items").and_then(Value::as_array) else {
            continue;
        };
        for item in items {
            let Some(full_name) = item.get("full_name").and_then(Value::as_str) else {
                continue;
            };
            let branch = item
                .get("default_branch")
                .and_then(Value::as_str)
                .unwrap_or("main");
            if !tree_cache.contains_key(full_name) {
                let tree_url = format!(
                    "https://api.github.com/repos/{full_name}/git/trees/{branch}?recursive=1"
                );
                let paths = fetch(&tree_url)
                    .ok()
                    .and_then(|body| serde_json::from_str::<Value>(&body).ok())
                    .and_then(|doc| doc.get("tree").and_then(Value::as_array).cloned())
                    .map(|nodes| {
                        nodes
                            .iter()
                            .filter_map(|node| {
                                node.get("path")
                                    .and_then(Value::as_str)
                                    .map(str::to_string)
                            })
                            .collect::<Vec<_>>()
                    });
                tree_cache.insert(full_name.to_string(), paths);
            }
            let Some(tree) = tree_cache.get(full_name).and_then(|value| value.as_ref()) else {
                continue;
            };
            let mut by_parent: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
            for path in tree {
                if let Some(rest) = path.strip_suffix("/SKILL.md") {
                    let name = rest.rsplit('/').next().unwrap_or(rest);
                    if remaining.contains_key(name) {
                        let parent = rest
                            .strip_suffix(&format!("/{name}"))
                            .filter(|value| !value.is_empty())
                            .unwrap_or(".")
                            .to_string();
                        by_parent.entry(parent).or_default().insert(name.to_string());
                    }
                } else if path == "SKILL.md" {
                    let repo_name = full_name.rsplit('/').next().unwrap_or_default();
                    if remaining.contains_key(repo_name) {
                        by_parent
                            .entry(".".to_string())
                            .or_default()
                            .insert(repo_name.to_string());
                    }
                }
            }
            let best = by_parent
                .into_iter()
                .max_by(|a, b| a.1.len().cmp(&b.1.len()).then(b.0.len().cmp(&a.0.len())));
            let Some((parent, matched)) = best else {
                continue;
            };
            if matched.is_empty() {
                continue;
            }
            let package_name = if matched.len() == 1 {
                matched.iter().next().cloned().unwrap_or_default()
            } else {
                repo_package_name(full_name)
            };
            let mut group_items = Vec::new();
            for name in matched {
                if let Some(dir) = remaining.remove(&name) {
                    group_items.push((name, dir));
                }
            }
            groups.push(SkillGroup {
                package_name,
                source: GroupSource::Repo {
                    repo: full_name.to_string(),
                    path: parent,
                },
                items: group_items,
            });
            if remaining.is_empty() {
                break 'queries;
            }
        }
    }
    (groups, remaining)
}

fn prefix_groups(candidates: BTreeMap<String, PathBuf>) -> Vec<SkillGroup> {
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    for name in candidates.keys() {
        if let Some(prefix) = name_prefix(name) {
            *counts.entry(prefix.to_string()).or_default() += 1;
        }
    }
    let mut groups = Vec::new();
    let mut bundles: BTreeMap<String, Vec<(String, PathBuf)>> = BTreeMap::new();
    for (name, path) in candidates {
        match name_prefix(&name) {
            Some(prefix) if counts.get(prefix).copied().unwrap_or(0) >= 2 => {
                bundles.entry(prefix.to_string()).or_default().push((name, path));
            }
            _ => groups.push(SkillGroup {
                package_name: name.clone(),
                source: GroupSource::Local,
                items: vec![(name, path)],
            }),
        }
    }
    for (prefix, items) in bundles {
        groups.push(SkillGroup {
            package_name: prefix,
            source: GroupSource::Local,
            items,
        });
    }
    groups
}

fn name_prefix(name: &str) -> Option<&str> {
    name.find(['-', '_'])
        .map(|idx| &name[..idx])
        // Short prefixes like `ui-` are too generic to imply one family.
        .filter(|prefix| prefix.len() >= 3)
}

fn common_prefix(items: &[(String, PathBuf)]) -> Option<String> {
    let first = name_prefix(&items.first()?.0)?.to_string();
    let all_same = items
        .iter()
        .all(|(name, _)| name_prefix(name) == Some(first.as_str()));
    all_same.then_some(first)
}

fn repo_package_name(repo: &str) -> String {
    let last = repo.rsplit('/').next().unwrap_or(repo);
    store::sanitize_id(last)
}

fn parent_dir_of(skill_path: &str) -> String {
    let trimmed = skill_path.trim().trim_start_matches("./").trim_end_matches('/');
    let parts: Vec<&str> = trimmed.split('/').collect();
    if parts.len() <= 1 {
        ".".to_string()
    } else {
        parts[..parts.len() - 1].join("/")
    }
}

fn common_parent(paths: &[String]) -> String {
    let mut iter = paths
        .iter()
        .map(|path| path.split('/').filter(|part| !part.is_empty() && *part != ".").collect::<Vec<_>>());
    let Some(first) = iter.next() else {
        return ".".to_string();
    };
    let mut common: Vec<&str> = first;
    for parts in iter {
        let same = common
            .iter()
            .zip(parts.iter())
            .take_while(|(a, b)| a == b)
            .count();
        common.truncate(same);
    }
    if common.is_empty() {
        ".".to_string()
    } else {
        common.join("/")
    }
}

fn urlencode(input: &str) -> String {
    let mut out = String::new();
    for byte in input.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// Extract `owner/repo` from a GitHub URL or a bare `owner/repo` string.
fn github_repo(input: &str) -> Option<String> {
    let trimmed = input.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return None;
    }
    let rest = if let Some(idx) = trimmed.find("github.com/") {
        &trimmed[idx + "github.com/".len()..]
    } else if let Some(idx) = trimmed.find("github.com:") {
        &trimmed[idx + "github.com:".len()..]
    } else if !trimmed.contains("://")
        && !trimmed.contains(char::is_whitespace)
        && trimmed.matches('/').count() == 1
    {
        trimmed
    } else {
        return None;
    };
    let mut parts = rest.split('/');
    let owner = parts.next()?;
    let repo = parts.next()?.trim_end_matches(".git");
    if valid_github_part(owner) && valid_github_part(repo) {
        Some(format!("{owner}/{repo}"))
    } else {
        None
    }
}

fn valid_github_part(part: &str) -> bool {
    !part.is_empty()
        && !part.starts_with('.')
        && part
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

fn first_package_arg(args: &[&str], subcommands: &[&str]) -> Option<String> {
    let mut index = 0;
    while index < args.len() {
        let arg = args[index];
        if matches!(arg, "--from" | "-p" | "--package") {
            return args.get(index + 1).map(|value| value.to_string());
        }
        if arg.starts_with('-') {
            index += 1;
            continue;
        }
        if subcommands.contains(&arg) {
            index += 1;
            continue;
        }
        return Some(arg.to_string());
    }
    None
}

fn strip_npm_version(spec: &str) -> String {
    if let Some(rest) = spec.strip_prefix('@') {
        if let Some(idx) = rest.find('@') {
            return spec[..idx + 1].to_string();
        }
        return spec.to_string();
    }
    match spec.find('@') {
        Some(idx) => spec[..idx].to_string(),
        None => spec.to_string(),
    }
}

fn strip_pypi_version(spec: &str) -> String {
    spec.split(['[', '=', '<', '>', '~', ' '])
        .next()
        .unwrap_or(spec)
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn skill(name: &str, dir: &std::path::Path) -> (String, PathBuf) {
        fs::create_dir_all(dir).unwrap();
        fs::write(dir.join("SKILL.md"), format!("---\nname: {name}\n---\n")).unwrap();
        (name.to_string(), dir.to_path_buf())
    }

    fn offline(_: &str) -> Result<String> {
        Err(CoreError::msg("offline"))
    }

    #[test]
    fn groups_lock_file_github_and_well_known_sources() {
        let tmp = tempfile::tempdir().unwrap();
        let env = AdapterEnv::for_test(tmp.path());
        let lock = serde_json::json!({
            "skills": {
                "web-a": {
                    "sourceType": "github",
                    "source": "acme/web-skills",
                    "skillPath": "skills/web-a/SKILL.md"
                },
                "web-b": {
                    "sourceType": "github",
                    "source": "acme/web-skills",
                    "skillPath": "skills/web-b/SKILL.md"
                },
                "apifox-one": {
                    "sourceType": "well-known",
                    "source": "apifox.com",
                    "sourceBaseUrl": "https://apifox.com"
                },
                "apifox-two": {
                    "sourceType": "well-known",
                    "source": "apifox.com",
                    "sourceBaseUrl": "https://apifox.com"
                }
            }
        });
        let lock_dir = env.real_home.join(".agents");
        fs::create_dir_all(&lock_dir).unwrap();
        fs::write(
            lock_dir.join(".skill-lock.json"),
            serde_json::to_string(&lock).unwrap(),
        )
        .unwrap();
        let base = tmp.path().join("skills");
        let candidates = vec![
            skill("web-a", &base.join("web-a")),
            skill("web-b", &base.join("web-b")),
            skill("apifox-one", &base.join("apifox-one")),
            skill("apifox-two", &base.join("apifox-two")),
        ];

        let groups = classify_skills(&env, candidates, &offline);
        let web = groups
            .iter()
            .find(|group| group.package_name == "web-skills")
            .unwrap();
        assert_eq!(
            web.source,
            GroupSource::Repo {
                repo: "acme/web-skills".to_string(),
                path: "skills".to_string()
            }
        );
        assert_eq!(web.items.len(), 2);

        let apifox = groups
            .iter()
            .find(|group| group.package_name == "apifox")
            .unwrap();
        assert_eq!(apifox.source, GroupSource::Local);
        assert_eq!(apifox.items.len(), 2);
    }

    #[test]
    fn discovers_repo_that_holds_scattered_skills() {
        let tmp = tempfile::tempdir().unwrap();
        let env = AdapterEnv::for_test(tmp.path());
        let base = tmp.path().join("skills");
        let candidates = vec![
            skill("banner-design", &base.join("banner-design")),
            skill("brand", &base.join("brand")),
            skill("ui-ux-pro-max", &base.join("ui-ux-pro-max")),
        ];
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
            if url.contains("api.github.com/repos/acme/ui-ux-pro-max-skill/git/trees/main") {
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
            Err(CoreError::msg("unexpected url"))
        };

        let groups = classify_skills(&env, candidates, &fetch);
        assert_eq!(groups.len(), 1);
        let group = &groups[0];
        assert_eq!(group.package_name, "ui-ux-pro-max-skill");
        assert_eq!(
            group.source,
            GroupSource::Repo {
                repo: "acme/ui-ux-pro-max-skill".to_string(),
                path: ".claude/skills".to_string()
            }
        );
        assert_eq!(group.items.len(), 3);
    }

    #[test]
    fn looks_up_mcp_repo_from_npm_and_pypi() {
        let npm = serde_json::json!({
            "command": "npx",
            "args": ["-y", "@acme/demo-mcp@1.2.3"]
        });
        let fetch = |url: &str| -> Result<String> {
            if url == "https://registry.npmjs.org/%40acme%2Fdemo-mcp" {
                return Ok(serde_json::json!({
                    "repository": { "url": "git+https://github.com/acme/demo-mcp.git" }
                })
                .to_string());
            }
            if url == "https://pypi.org/pypi/blender-mcp/json" {
                return Ok(serde_json::json!({
                    "info": { "project_urls": { "Source": "https://github.com/acme/blender-mcp" } }
                })
                .to_string());
            }
            Err(CoreError::msg("unexpected url"))
        };
        assert_eq!(
            lookup_mcp_repo(&npm, &fetch),
            Some("acme/demo-mcp".to_string())
        );
        let pypi = serde_json::json!({ "command": "uvx", "args": ["blender-mcp"] });
        assert_eq!(
            lookup_mcp_repo(&pypi, &fetch),
            Some("acme/blender-mcp".to_string())
        );
        let unknown = serde_json::json!({ "command": "my-server" });
        assert_eq!(lookup_mcp_repo(&unknown, &fetch), None);
    }

    #[test]
    fn parses_github_repo_urls() {
        assert_eq!(
            github_repo("git+https://github.com/acme/demo.git"),
            Some("acme/demo".to_string())
        );
        assert_eq!(github_repo("acme/demo"), Some("acme/demo".to_string()));
        assert_eq!(github_repo("https://example.com/acme/demo"), None);
    }

    #[test]
    fn short_prefixes_do_not_bundle_unrelated_skills() {
        let tmp = tempfile::tempdir().unwrap();
        let env = AdapterEnv::for_test(tmp.path());
        let base = tmp.path().join("skills");
        let candidates = vec![
            skill("ui-styling", &base.join("ui-styling")),
            skill("ui-ux-pro-max", &base.join("ui-ux-pro-max")),
        ];
        let groups = classify_skills(&env, candidates, &offline);
        assert_eq!(groups.len(), 2);
        assert!(groups.iter().all(|group| group.items.len() == 1));
    }
}
