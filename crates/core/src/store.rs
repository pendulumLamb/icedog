use crate::error::{CoreError, Result};
use crate::model::{PackageKind, PackageSource};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use walkdir::WalkDir;

pub struct StagedPackage {
    pub dir: PathBuf,
    pub kind: PackageKind,
    pub digest: String,
    pub commit: Option<String>,
}

impl StagedPackage {
    pub fn discard(self) {
        let _ = fs::remove_dir_all(&self.dir);
    }

    pub fn commit_into(self, dest: &Path) -> Result<()> {
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::rename(&self.dir, dest)?;
        Ok(())
    }
}

pub fn path_string(path: &Path) -> String {
    let text = path.to_string_lossy();
    if let Some(rest) = text.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{rest}")
    } else if let Some(rest) = text.strip_prefix(r"\\?\") {
        rest.to_string()
    } else {
        text.into_owned()
    }
}

pub fn sanitize_id(raw: &str) -> String {
    let cleaned: String = raw
        .trim()
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || matches!(c, '-' | '_' | '.') {
                c
            } else {
                '-'
            }
        })
        .collect();
    let trimmed = cleaned.trim_matches('.');
    if trimmed.is_empty() {
        "unnamed".to_string()
    } else {
        trimmed.to_string()
    }
}

pub fn validate_package_name(name: &str) -> Result<()> {
    if name.is_empty()
        || name.starts_with('.')
        || name.ends_with('.')
        || name.chars().any(|c| {
            c.is_whitespace()
                || c.is_control()
                || matches!(c, '/' | '\\' | ':' | '<' | '>' | '"' | '|' | '?' | '*')
        })
        || !name
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | '.'))
    {
        return Err(CoreError::msg(format!(
            "invalid package or config name: {name:?}"
        )));
    }
    Ok(())
}

pub fn parse_source(input: &str, subpath: Option<String>) -> Result<PackageSource> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Err(CoreError::msg("package source is empty"));
    }
    let local = Path::new(trimmed);
    let path = subpath
        .map(|p| p.trim().replace('\\', "/"))
        .filter(|p| !p.is_empty())
        .unwrap_or_else(|| ".".to_string());

    if local.exists() {
        let target = if path == "." {
            local.to_path_buf()
        } else {
            local.join(&path)
        };
        let absolute = fs::canonicalize(&target).map_err(|_| {
            CoreError::msg(format!(
                "local package subpath not found: {}",
                target.display()
            ))
        })?;
        return Ok(PackageSource::Local {
            path: path_string(&absolute),
        });
    }

    if let Some(rest) = trimmed
        .strip_prefix("https://github.com/")
        .or_else(|| trimmed.strip_prefix("http://github.com/"))
        .or_else(|| trimmed.strip_prefix("github.com/"))
    {
        let rest = rest.trim_end_matches(".git");
        let parts: Vec<&str> = rest.split('/').filter(|p| !p.is_empty()).collect();
        if parts.len() < 2 {
            return Err(CoreError::msg(format!("invalid GitHub url: {trimmed}")));
        }
        let repo = format!("{}/{}", parts[0], parts[1]);
        let mut resolved_path = path;
        if resolved_path == "." && parts.len() >= 5 && parts[2] == "tree" {
            resolved_path = parts[4..].join("/");
        }
        return Ok(PackageSource::Github {
            repo,
            path: resolved_path,
        });
    }

    if !trimmed.contains("://") && !trimmed.starts_with("git@") {
        let parts: Vec<&str> = trimmed.split('/').collect();
        if parts.len() == 2
            && !parts[0].is_empty()
            && !parts[1].is_empty()
            && !parts[0].contains('.')
            && !parts[1].contains('.')
        {
            return Ok(PackageSource::Github {
                repo: format!("{}/{}", parts[0], parts[1]),
                path,
            });
        }
    }

    if trimmed.contains("://") || trimmed.starts_with("git@") || trimmed.ends_with(".git") {
        return Ok(PackageSource::Git {
            url: trimmed.to_string(),
            path,
        });
    }

    Err(CoreError::msg(format!(
        "source not found as local path and not recognized as git repository: {trimmed}"
    )))
}

pub fn clone_url(source: &PackageSource) -> Option<String> {
    match source {
        PackageSource::Github { repo, .. } => Some(format!("https://github.com/{repo}.git")),
        PackageSource::Git { url, .. } => Some(url.clone()),
        PackageSource::Local { .. } => None,
    }
}

fn is_git_source(source: &PackageSource) -> bool {
    !matches!(source, PackageSource::Local { .. })
}

fn run_command(mut command: Command, label: &str) -> Result<String> {
    let output = command
        .output()
        .map_err(|e| CoreError::msg(format!("{label} failed to start: {e}")))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
        let detail = if !stderr.is_empty() { stderr } else { stdout };
        return Err(CoreError::msg(format!("{label} failed: {detail}")));
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

fn unique_temp_dir(cache_dir: &Path, prefix: &str) -> Result<PathBuf> {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let dir = cache_dir
        .join("tmp")
        .join(format!("{prefix}-{}-{nanos}", std::process::id()));
    fs::create_dir_all(&dir)?;
    Ok(dir)
}

fn copy_source_tree(src: &Path, dst: &Path) -> Result<()> {
    if !src.is_dir() {
        return Err(CoreError::msg(format!(
            "package subpath is not a directory: {}",
            src.display()
        )));
    }
    fs::create_dir_all(dst)?;
    for entry in WalkDir::new(src).follow_links(false) {
        let entry = entry.map_err(|e| CoreError::msg(e.to_string()))?;
        let rel = entry.path().strip_prefix(src).unwrap_or(entry.path());
        if rel.as_os_str().is_empty() {
            continue;
        }
        if rel.components().any(|c| c.as_os_str() == ".git") {
            continue;
        }
        let target = dst.join(rel);
        if entry.file_type().is_dir() {
            fs::create_dir_all(&target)?;
        } else if entry.file_type().is_file() {
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent)?;
            }
            fs::copy(entry.path(), &target)?;
        }
    }
    Ok(())
}

fn resolve_subpath(root: &Path, subpath: &str) -> Result<PathBuf> {
    let trimmed = subpath.trim();
    if trimmed.is_empty() || trimmed == "." || trimmed == "./" {
        return Ok(root.to_path_buf());
    }
    let joined = root.join(trimmed);
    let canonical_root = fs::canonicalize(root)?;
    let canonical = fs::canonicalize(&joined).map_err(|_| {
        CoreError::msg(format!(
            "package subpath not found in repository: {trimmed}"
        ))
    })?;
    if !canonical.starts_with(&canonical_root) {
        return Err(CoreError::msg(format!(
            "package subpath escapes repository root: {trimmed}"
        )));
    }
    Ok(canonical)
}

pub fn is_skill_dir(dir: &Path) -> bool {
    dir.join("SKILL.md").is_file()
}

/// Skill subdirectories of a multi-skill package snapshot, sorted by name.
pub fn bundle_skill_dirs(dir: &Path) -> Vec<(String, PathBuf)> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') {
            continue;
        }
        let path = entry.path();
        if path.is_dir() && is_skill_dir(&path) {
            out.push((name, path));
        }
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

/// Skill entries of a package snapshot as `(link name, directory)`.
/// A root `SKILL.md` is a single skill linked under the package name; otherwise
/// immediate subdirectories containing `SKILL.md` form a multi-skill bundle.
pub fn skill_entries(package_dir: &Path, package_name: &str) -> Result<Vec<(String, PathBuf)>> {
    if is_skill_dir(package_dir) {
        return Ok(vec![(package_name.to_string(), package_dir.to_path_buf())]);
    }
    let entries = bundle_skill_dirs(package_dir);
    if entries.is_empty() {
        return Err(CoreError::msg(format!(
            "package snapshot has no skill content: {}",
            package_dir.display()
        )));
    }
    Ok(entries)
}

/// Default package name hint for a bundle: the shared prefix before `-`/`_`
/// of its skill directory names (e.g. `apifox-*` -> `apifox`).
pub fn bundle_name_prefix(dir: &Path) -> Option<String> {
    if is_skill_dir(dir) {
        return None;
    }
    let names: Vec<String> = bundle_skill_dirs(dir).into_iter().map(|(n, _)| n).collect();
    if names.len() < 2 {
        return None;
    }
    let prefixes: Vec<Option<&str>> = names
        .iter()
        .map(|name| {
            name.find(['-', '_'])
                .map(|idx| &name[..idx])
                .filter(|prefix| !prefix.is_empty())
        })
        .collect();
    let first = (*prefixes.first()?)?;
    if prefixes.iter().all(|prefix| *prefix == Some(first)) {
        Some(first.to_string())
    } else {
        None
    }
}

pub fn detect_package_kind(dir: &Path) -> Result<PackageKind> {
    let has_skill = is_skill_dir(dir);
    let has_mcp = dir.join("mcp.toml").is_file();
    match (has_skill, has_mcp) {
        (true, false) => Ok(PackageKind::Skill),
        (false, true) => {
            let text = fs::read_to_string(dir.join("mcp.toml"))?;
            let value: toml::Value = toml::from_str(&text)?;
            let table = value
                .as_table()
                .ok_or_else(|| CoreError::msg("mcp.toml must be a TOML table"))?;
            if !table.contains_key("command") && !table.contains_key("url") {
                return Err(CoreError::msg("mcp.toml requires command or url"));
            }
            Ok(PackageKind::Mcp)
        }
        (true, true) => Err(CoreError::msg(
            "package contains both SKILL.md and mcp.toml",
        )),
        (false, false) => {
            if bundle_skill_dirs(dir).is_empty() {
                Err(CoreError::msg(
                    "package must contain SKILL.md, mcp.toml, or skill subdirectories with SKILL.md",
                ))
            } else {
                Ok(PackageKind::Skill)
            }
        }
    }
}

pub fn mcp_manifest(version_dir: &Path) -> Result<serde_json::Value> {
    let text = fs::read_to_string(version_dir.join("mcp.toml"))?;
    let value: toml::Value = toml::from_str(&text)?;
    let table = value
        .as_table()
        .ok_or_else(|| CoreError::msg("mcp.toml must be a TOML table"))?;
    let mut object = serde_json::Map::new();
    for (key, item) in table {
        if key == "name" || key == "description" {
            continue;
        }
        object.insert(key.clone(), toml_value_to_json(item)?);
    }
    Ok(serde_json::Value::Object(object))
}

fn toml_value_to_json(value: &toml::Value) -> Result<serde_json::Value> {
    Ok(match value {
        toml::Value::String(v) => serde_json::Value::String(v.clone()),
        toml::Value::Integer(v) => serde_json::Value::Number((*v).into()),
        toml::Value::Float(v) => serde_json::Number::from_f64(*v)
            .map(serde_json::Value::Number)
            .unwrap_or(serde_json::Value::Null),
        toml::Value::Boolean(v) => serde_json::Value::Bool(*v),
        toml::Value::Datetime(v) => serde_json::Value::String(v.to_string()),
        toml::Value::Array(items) => serde_json::Value::Array(
            items
                .iter()
                .map(toml_value_to_json)
                .collect::<Result<Vec<_>>>()?,
        ),
        toml::Value::Table(table) => {
            let mut map = serde_json::Map::new();
            for (k, v) in table {
                map.insert(k.clone(), toml_value_to_json(v)?);
            }
            serde_json::Value::Object(map)
        }
    })
}

pub fn digest_dir(dir: &Path) -> Result<String> {
    let mut files: Vec<PathBuf> = Vec::new();
    for entry in WalkDir::new(dir).follow_links(false) {
        let entry = entry.map_err(|e| CoreError::msg(e.to_string()))?;
        if !entry.file_type().is_file() {
            continue;
        }
        let rel = entry.path().strip_prefix(dir).unwrap_or(entry.path());
        if rel.components().any(|c| c.as_os_str() == ".git") {
            continue;
        }
        files.push(rel.to_path_buf());
    }
    files.sort();
    let mut hasher = Sha256::new();
    for rel in files {
        let rel_str = rel.to_string_lossy().replace('\\', "/");
        hasher.update(rel_str.as_bytes());
        hasher.update([0u8]);
        let bytes = fs::read(dir.join(&rel))?;
        hasher.update(&bytes);
        hasher.update([0u8]);
    }
    let digest = hasher.finalize();
    let hex: String = digest.iter().map(|b| format!("{b:02x}")).collect();
    Ok(format!("sha256:{hex}"))
}

fn hash_text(text: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(text.as_bytes());
    let hex: String = hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    hex[..16].to_string()
}

fn extract_parent_ref_names(text: &str) -> Vec<String> {
    let bytes = text.as_bytes();
    let mut names = Vec::new();
    let mut i = 0usize;
    while i + 3 <= bytes.len() {
        if bytes[i] == b'.' && bytes[i + 1] == b'.' && bytes[i + 2] == b'/' {
            if i > 0 && matches!(bytes[i - 1], b'.' | b'/') {
                i += 1;
                continue;
            }
            let mut segment = String::new();
            for ch in text[i + 3..].chars() {
                if ch.is_alphanumeric() || matches!(ch, '-' | '_' | '.') {
                    segment.push(ch);
                } else {
                    break;
                }
            }
            if !segment.is_empty() && segment != "." && segment != ".." {
                names.push(segment);
            }
            i += 3;
        } else {
            i += 1;
        }
    }
    names
}

fn skill_ref_targets(skill_dir: &Path) -> BTreeSet<String> {
    let mut targets = BTreeSet::new();
    for entry in WalkDir::new(skill_dir).follow_links(false).into_iter().flatten() {
        if !entry.file_type().is_file() {
            continue;
        }
        let path = entry.path();
        if path.components().any(|c| c.as_os_str() == ".git") {
            continue;
        }
        let is_markdown = matches!(
            path.extension().and_then(|e| e.to_str()),
            Some("md") | Some("MD") | Some("markdown")
        );
        if !is_markdown {
            continue;
        }
        let Ok(text) = fs::read_to_string(path) else {
            continue;
        };
        targets.extend(extract_parent_ref_names(&text));
    }
    targets
}

fn sibling_skill_dirs(parent: &Path) -> BTreeMap<String, PathBuf> {
    let Ok(entries) = fs::read_dir(parent) else {
        return BTreeMap::new();
    };
    let mut map = BTreeMap::new();
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') {
            continue;
        }
        let path = entry.path();
        if path.is_dir() && is_skill_dir(&path) {
            map.insert(name, path);
        }
    }
    map
}

fn discover_skill_component(entry_dir: &Path) -> Result<Vec<(String, PathBuf)>> {
    let entry_name = entry_dir
        .file_name()
        .and_then(|name| name.to_str())
        .map(str::to_string)
        .ok_or_else(|| CoreError::msg("skill directory has no usable name"))?;
    let Some(parent) = entry_dir.parent() else {
        return Ok(vec![(entry_name, entry_dir.to_path_buf())]);
    };
    let siblings = sibling_skill_dirs(parent);
    if siblings.len() <= 1 || !siblings.contains_key(&entry_name) {
        return Ok(vec![(entry_name, entry_dir.to_path_buf())]);
    }
    let mut adjacency: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for (name, dir) in &siblings {
        for target in skill_ref_targets(dir) {
            if target == *name || !siblings.contains_key(&target) {
                continue;
            }
            adjacency.entry(name.clone()).or_default().insert(target.clone());
            adjacency.entry(target).or_default().insert(name.clone());
        }
    }
    let mut seen = BTreeSet::new();
    let mut queue = VecDeque::new();
    queue.push_back(entry_name.clone());
    while let Some(current) = queue.pop_front() {
        if !seen.insert(current.clone()) {
            continue;
        }
        if let Some(neighbors) = adjacency.get(&current) {
            for name in neighbors {
                if !seen.contains(name) {
                    queue.push_back(name.clone());
                }
            }
        }
    }
    let mut entries = Vec::new();
    for name in seen {
        if let Some(dir) = siblings.get(&name) {
            entries.push((name.clone(), dir.clone()));
        }
    }
    if entries.len() <= 1 {
        Ok(vec![(entry_name, entry_dir.to_path_buf())])
    } else {
        Ok(entries)
    }
}

fn populate_staging(src: &Path, dest: &Path, discover: bool) -> Result<()> {
    fs::create_dir_all(dest)?;
    if is_skill_dir(src) {
        let component = if discover {
            discover_skill_component(src)?
        } else {
            Vec::new()
        };
        if component.len() > 1 {
            for (name, dir) in component {
                copy_source_tree(&dir, &dest.join(name))?;
            }
        } else {
            copy_source_tree(src, dest)?;
        }
    } else if src.join("mcp.toml").is_file() {
        copy_source_tree(src, dest)?;
    } else {
        let subs = bundle_skill_dirs(src);
        if subs.is_empty() {
            return Err(CoreError::msg("package must contain SKILL.md or mcp.toml"));
        }
        for (name, dir) in subs {
            copy_source_tree(&dir, &dest.join(name))?;
        }
    }
    Ok(())
}

pub fn stage_local_package(
    source_path: &str,
    subpath: &str,
    cache_dir: &Path,
) -> Result<StagedPackage> {
    let root = Path::new(source_path);
    let src = resolve_subpath(root, subpath)?;
    let temp = unique_temp_dir(cache_dir, "stage")?;
    if let Err(err) = populate_staging(&src, &temp, true) {
        let _ = fs::remove_dir_all(&temp);
        return Err(err);
    }
    let kind = match detect_package_kind(&temp) {
        Ok(kind) => kind,
        Err(err) => {
            let _ = fs::remove_dir_all(&temp);
            return Err(err);
        }
    };
    let digest = digest_dir(&temp)?;
    Ok(StagedPackage {
        dir: temp,
        kind,
        digest,
        commit: None,
    })
}

pub fn stage_git_package(
    source: &PackageSource,
    git_ref: Option<&str>,
    cache_dir: &Path,
) -> Result<StagedPackage> {
    let url = clone_url(source)
        .ok_or_else(|| CoreError::msg("local package has no remote repository"))?;
    let subpath = source.subpath();
    let temp = unique_temp_dir(cache_dir, "stage")?;
    let clone_dir = temp.join("repo");
    let mut clone = Command::new("git");
    clone.arg("clone").arg("--depth").arg("1");
    if let Some(git_ref) = git_ref {
        clone.arg("--branch").arg(git_ref);
    }
    clone.arg(&url).arg(&clone_dir);
    if let Err(err) = run_command(clone, "git clone") {
        let _ = fs::remove_dir_all(&temp);
        return Err(err);
    }
    let commit = run_command(
        {
            let mut cmd = Command::new("git");
            cmd.arg("-C").arg(&clone_dir).arg("rev-parse").arg("HEAD");
            cmd
        },
        "git rev-parse",
    )
    .ok();
    let content_src = match resolve_subpath(&clone_dir, subpath) {
        Ok(path) => path,
        Err(err) => {
            let _ = fs::remove_dir_all(&temp);
            return Err(err);
        }
    };
    let discover = fs::canonicalize(&clone_dir)
        .ok()
        .zip(content_src.parent())
        .is_some_and(|(clone_root, parent)| parent.starts_with(clone_root));
    let staging = temp.join("pkg");
    let copy_result = populate_staging(&content_src, &staging, discover);
    let _ = fs::remove_dir_all(&clone_dir);
    if let Err(err) = copy_result {
        let _ = fs::remove_dir_all(&temp);
        return Err(err);
    }
    let kind = match detect_package_kind(&staging) {
        Ok(kind) => kind,
        Err(err) => {
            let _ = fs::remove_dir_all(&temp);
            return Err(err);
        }
    };
    let digest = digest_dir(&staging)?;
    Ok(StagedPackage {
        dir: staging,
        kind,
        digest,
        commit,
    })
}

/// Resolve the latest stable tag of a remote repository. Returns None when the
/// repository has no tags (caller falls back to the default branch HEAD).
pub fn latest_remote_tag(source: &PackageSource, cache_dir: &Path) -> Result<Option<String>> {
    if !is_git_source(source) {
        return Ok(None);
    }
    let url = clone_url(source).ok_or_else(|| CoreError::msg("package has no remote repository"))?;
    let repos_dir = cache_dir.join("repos");
    fs::create_dir_all(&repos_dir)?;
    let repo_dir = repos_dir.join(hash_text(&url));
    if !repo_dir.exists() {
        let mut clone = Command::new("git");
        clone
            .arg("clone")
            .arg("--bare")
            .arg("--filter=blob:none")
            .arg(&url)
            .arg(&repo_dir);
        if let Err(err) = run_command(clone, "git clone --bare") {
            let _ = fs::remove_dir_all(&repo_dir);
            return Err(err);
        }
    } else {
        let mut fetch = Command::new("git");
        fetch
            .arg("-C")
            .arg(&repo_dir)
            .arg("fetch")
            .arg("--tags")
            .arg("--force")
            .arg("--prune")
            .arg("origin");
        run_command(fetch, "git fetch --tags")?;
    }

    let mut list = Command::new("git");
    list.arg("-C")
        .arg(&repo_dir)
        .arg("for-each-ref")
        .arg("refs/tags")
        .arg("--format=%(refname:short)%09%(creatordate:iso-strict)");
    let output = run_command(list, "git for-each-ref")?;
    let mut rows: Vec<(String, Option<String>)> = Vec::new();
    for line in output.lines() {
        let mut fields = line.splitn(2, '\t');
        let version = fields.next().unwrap_or("").trim().to_string();
        if version.is_empty() {
            continue;
        }
        let date = fields
            .next()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        rows.push((version, date));
    }
    rows.sort_by(|a, b| match (&b.1, &a.1) {
        (Some(bd), Some(ad)) => bd.cmp(ad),
        _ => b.0.cmp(&a.0),
    });
    let latest = rows
        .iter()
        .find(|(version, _)| !version.contains('-'))
        .or_else(|| rows.first())
        .map(|(version, _)| version.clone());
    Ok(latest)
}
