use crate::error::{CoreError, Result};
use crate::model::{PackageKind, PackageSource};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use walkdir::WalkDir;

pub struct StagedPackage {
    pub dir: PathBuf,
    pub kind: PackageKind,
    pub digest: String,
    pub commit: Option<String>,
    pub default_name: Option<String>,
}

impl StagedPackage {
    /// 丢弃暂存目录（未提交或导入被拒时清理）。
    pub fn discard(self) {
        let _ = fs::remove_dir_all(&self.dir);
    }

    /// 把暂存目录原样移入 store 快照位置；要求暂存与目标在同一文件系统（同在 state 目录下）。
    pub fn commit_into(self, dest: &Path) -> Result<()> {
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent)?;
        }
        if let Err(err) = fs::rename(&self.dir, dest) {
            let _ = fs::remove_dir_all(&self.dir);
            return Err(err.into());
        }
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
        || is_reserved_device_name(name)
    {
        return Err(CoreError::msg(format!(
            "invalid package or config name: {name:?}"
        )));
    }
    Ok(())
}

/// Windows refuses to create directories with legacy device names (CON, NUL, COM1, ...).
fn is_reserved_device_name(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or(name).to_ascii_uppercase();
    matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (stem.len() == 4
            && (stem.starts_with("COM") || stem.starts_with("LPT"))
            && matches!(stem.as_bytes()[3], b'1'..=b'9'))
}

pub fn parse_source(input: &str, subpath: Option<String>) -> Result<PackageSource> {
    let trimmed = input.trim();
    // 本地目录优先于命令与 git 识别；git clone 由调用方稍后联网执行，这里只解析来源。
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

    if !trimmed.contains("://") && !trimmed.starts_with("git@") && !trimmed.contains(':') {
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
        PackageSource::Local { .. } | PackageSource::Command { .. } => None,
    }
}

fn is_git_source(source: &PackageSource) -> bool {
    matches!(
        source,
        PackageSource::Github { .. } | PackageSource::Git { .. }
    )
}

const COMMAND_RUNNERS: [&str; 15] = [
    "npx", "bunx", "pnpx", "uvx", "uv", "pipx", "node", "python", "python3", "deno", "docker",
    "npm", "pnpm", "yarn", "cargo",
];

pub fn split_command(input: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut quote: Option<char> = None;
    let mut pending = false;
    for ch in input.chars() {
        match quote {
            Some(q) if ch == q => quote = None,
            Some(_) => current.push(ch),
            None if ch == '"' || ch == '\'' => {
                quote = Some(ch);
                pending = true;
            }
            None if ch.is_whitespace() => {
                if pending {
                    tokens.push(std::mem::take(&mut current));
                    pending = false;
                }
            }
            None => {
                current.push(ch);
                pending = true;
            }
        }
    }
    if pending {
        tokens.push(current);
    }
    tokens
}

/// Returns the tokenized launch command when the input is a shell command rather
/// than a package address.
pub fn command_tokens(input: &str) -> Option<Vec<String>> {
    let trimmed = input.trim();
    if trimmed.is_empty() || trimmed.lines().count() > 1 || Path::new(trimmed).exists() {
        return None;
    }
    let tokens = split_command(trimmed);
    if tokens.len() < 2 {
        return None;
    }
    let exe = tokens[0].rsplit(['/', '\\']).next().unwrap_or(&tokens[0]);
    let exe = exe
        .trim_end_matches(".exe")
        .trim_end_matches(".cmd")
        .trim_end_matches(".bat");
    (COMMAND_RUNNERS.contains(&exe) || exe == "sh" || exe == "bash").then_some(tokens)
}

/// Picks a repository address out of a launch command, e.g. `npx skills add <url>`.
pub fn command_repo(tokens: &[String]) -> Option<String> {
    tokens.iter().skip(1).find_map(|token| {
        if token.starts_with("http://") || token.starts_with("https://") || token.starts_with("git@")
        {
            return Some(token.clone());
        }
        if token.starts_with('-')
            || token.starts_with('@')
            || token.starts_with('.')
            || token.contains(':')
            || token.contains('\\')
        {
            return None;
        }
        let parts: Vec<&str> = token.split('/').collect();
        if parts.len() == 2
            && !parts[0].is_empty()
            && !parts[1].is_empty()
            && !parts[0].contains('.')
            && !parts[1].contains('.')
        {
            return Some(token.clone());
        }
        None
    })
}

pub fn command_package_name(command: &str) -> String {
    let tokens = split_command(command);
    for token in tokens.iter().skip(1) {
        if token.starts_with('-') {
            continue;
        }
        let base = token.rsplit('/').next().unwrap_or(token);
        let base = base.split('@').next().unwrap_or(base);
        let base = base.trim_end_matches(".exe");
        if !base.is_empty() {
            return sanitize_id(base);
        }
    }
    format!("mcp-{}", &hash_text(command)[..8])
}

pub fn stage_command_package(command: &str, cache_dir: &Path) -> Result<StagedPackage> {
    let tokens = split_command(command);
    let exe = tokens
        .first()
        .cloned()
        .ok_or_else(|| CoreError::msg("package source is empty"))?;
    let mut manifest = toml::value::Table::new();
    manifest.insert("command".to_string(), toml::Value::String(exe));
    manifest.insert(
        "args".to_string(),
        toml::Value::Array(
            tokens[1..]
                .iter()
                .cloned()
                .map(toml::Value::String)
                .collect(),
        ),
    );
    let text = toml::to_string(&toml::Value::Table(manifest))
        .map_err(|err| CoreError::msg(err.to_string()))?;
    let temp = unique_temp_dir(cache_dir, "stage")?;
    if let Err(err) = fs::write(temp.join("mcp.toml"), text) {
        let _ = fs::remove_dir_all(&temp);
        return Err(err.into());
    }
    let digest = digest_dir(&temp)?;
    Ok(StagedPackage {
        dir: temp,
        kind: PackageKind::Mcp,
        digest,
        commit: None,
        default_name: Some(command_package_name(command)),
    })
}

fn json_to_toml(value: &serde_json::Value) -> Option<toml::Value> {
    Some(match value {
        serde_json::Value::String(text) => toml::Value::String(text.clone()),
        serde_json::Value::Bool(flag) => toml::Value::Boolean(*flag),
        serde_json::Value::Number(number) => {
            if let Some(int) = number.as_i64() {
                toml::Value::Integer(int)
            } else {
                toml::Value::Float(number.as_f64()?)
            }
        }
        serde_json::Value::Array(items) => toml::Value::Array(
            items.iter().map(json_to_toml).collect::<Option<Vec<_>>>()?,
        ),
        serde_json::Value::Object(map) => toml::Value::Table(
            map.iter()
                .map(|(key, item)| json_to_toml(item).map(|value| (key.clone(), value)))
                .collect::<Option<toml::value::Table>>()?,
        ),
        serde_json::Value::Null => return None,
    })
}

fn server_entry(value: &serde_json::Value) -> Option<serde_json::Value> {
    let map = value.as_object()?;
    if map.contains_key("command") || map.contains_key("url") {
        return Some(value.clone());
    }
    if let Some(servers) = map.get("mcpServers").and_then(|item| item.as_object())
        && let Some(entry) = servers.values().next()
    {
        return server_entry(entry);
    }
    map.values().find_map(server_entry)
}

fn mcp_manifest_from_text(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    for (index, byte) in bytes.iter().enumerate() {
        if *byte != b'{' {
            continue;
        }
        let mut depth = 0usize;
        let mut end = None;
        for (offset, current) in bytes[index..].iter().enumerate() {
            match current {
                b'{' => depth += 1,
                b'}' => {
                    depth -= 1;
                    if depth == 0 {
                        end = Some(index + offset + 1);
                        break;
                    }
                }
                _ => {}
            }
        }
        let Some(end) = end else { continue };
        let Ok(value) = serde_json::from_str::<serde_json::Value>(&text[index..end]) else {
            continue;
        };
        let Some(entry) = server_entry(&value) else {
            continue;
        };
        let Some(table) = entry.as_object() else {
            continue;
        };
        let toml_value = table
            .iter()
            .map(|(key, item)| json_to_toml(item).map(|value| (key.clone(), value)))
            .collect::<Option<toml::value::Table>>()?;
        if let Ok(rendered) = toml::to_string(&toml::Value::Table(toml_value)) {
            return Some(rendered);
        }
    }
    None
}

/// Derives an MCP manifest from a repository that ships no `mcp.toml`, using
/// `package.json` first and documented `mcpServers` snippets second.
fn repo_mcp_manifest(src: &Path) -> Option<String> {
    if let Some(manifest) = npm_mcp_manifest(src) {
        return Some(manifest);
    }
    let Ok(entries) = fs::read_dir(src) else {
        return None;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let is_markdown = matches!(
            path.extension().and_then(|e| e.to_str()),
            Some("md") | Some("MD") | Some("markdown")
        );
        if !is_markdown {
            continue;
        }
        let name = path
            .file_name()
            .map(|value| value.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_default();
        if !name.starts_with("readme") {
            continue;
        }
        let Ok(text) = fs::read_to_string(&path) else {
            continue;
        };
        if let Some(manifest) = mcp_manifest_from_text(&text) {
            return Some(manifest);
        }
    }
    None
}

fn npm_mcp_manifest(src: &Path) -> Option<String> {
    let text = fs::read_to_string(src.join("package.json")).ok()?;
    let value: serde_json::Value = serde_json::from_str(&text).ok()?;
    let name = value.get("name")?.as_str()?.trim();
    if name.is_empty() {
        return None;
    }
    let has_bin = value.get("bin").is_some();
    let mentions_mcp = text.contains("modelcontextprotocol") || text.contains("\"mcp\"");
    if !has_bin && !mentions_mcp {
        return None;
    }
    Some(format!(
        "command = \"npx\"\nargs = [\"-y\", {}]\n",
        toml::Value::String(name.to_string())
    ))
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

/// Automatic adoption replaces the source directory with a link. Leave any
/// tree containing data omitted by copy_source_tree in its original location.
pub(crate) fn can_adopt_skill(src: &Path) -> bool {
    WalkDir::new(src)
        .follow_links(false)
        .follow_root_links(false)
        .into_iter()
        .all(|entry| {
            entry.is_ok_and(|entry| {
                let kind = entry.file_type();
                entry.file_name() != ".git" && (kind.is_dir() || kind.is_file())
            })
        })
}

/// 拷贝用户目录为包快照：跳过 `.git` 与符号链接（`follow_links(false)` 且只复制普通文件），
/// 避免把用户仓库的元数据或指向外部的链接带进 store。还原托管链接时也用它复制回实体目录。
pub(crate) fn copy_source_tree(src: &Path, dst: &Path) -> Result<()> {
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

/// 解析并校验仓库子路径，必须落在仓库根目录内（防止 `../` 逃逸读取仓库外文件）。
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

/// Extract the frontmatter `description` of a skill directory's SKILL.md.
pub fn skill_description(skill_dir: &Path) -> String {
    let Ok(text) = fs::read_to_string(skill_dir.join("SKILL.md")) else {
        return String::new();
    };
    parse_frontmatter_description(&text).unwrap_or_default()
}

fn parse_frontmatter_description(text: &str) -> Option<String> {
    let mut lines = text.lines();
    if lines.next()?.trim() != "---" {
        return None;
    }
    let mut collecting = false;
    let mut block: Vec<String> = Vec::new();
    for line in lines {
        let trimmed = line.trim();
        if trimmed == "---" {
            break;
        }
        if collecting {
            if line.starts_with(' ') || line.starts_with('\t') {
                block.push(trimmed.to_string());
                continue;
            }
            break;
        }
        let Some(rest) = trimmed.strip_prefix("description:") else {
            continue;
        };
        let value = rest.trim();
        if value.is_empty() || matches!(value, ">" | ">-" | "|" | "|-") {
            collecting = true;
        } else {
            return Some(strip_yaml_quotes(value));
        }
    }
    if block.is_empty() {
        None
    } else {
        Some(block.join(" "))
    }
}

fn strip_yaml_quotes(value: &str) -> String {
    let v = value.trim();
    if v.len() >= 2 {
        let bytes = v.as_bytes();
        let quoted = (bytes[0] == b'"' && bytes[v.len() - 1] == b'"')
            || (bytes[0] == b'\'' && bytes[v.len() - 1] == b'\'');
        if quoted {
            return v[1..v.len() - 1].to_string();
        }
    }
    v.to_string()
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

/// 按内容计算快照 digest（忽略 `.git`），用于判断更新与去重。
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

fn plugin_manifest(root: &Path) -> Option<(String, Option<String>)> {
    for rel in [
        ".claude-plugin/plugin.json",
        ".kimi-plugin/plugin.json",
        ".codex-plugin/plugin.json",
    ] {
        let path = root.join(rel);
        if !path.is_file() {
            continue;
        }
        let Ok(text) = fs::read_to_string(&path) else {
            continue;
        };
        let Ok(value) = serde_json::from_str::<serde_json::Value>(&text) else {
            continue;
        };
        let name = value
            .get("name")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .map(str::to_string);
        let skills = value
            .get("skills")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .map(str::to_string);
        if name.is_some() || skills.is_some() {
            return Some((name.unwrap_or_default(), skills));
        }
    }
    None
}

fn plugin_default_name(root: &Path) -> Option<String> {
    let (name, _) = plugin_manifest(root)?;
    if name.is_empty() {
        None
    } else {
        Some(sanitize_id(&name))
    }
}

fn nested_skill_collection(root: &Path) -> Option<(PathBuf, Option<String>)> {
    let (plugin_name, manifest_skills) = plugin_manifest(root)
        .map(|(name, skills)| ((!name.is_empty()).then_some(name), skills))
        .unwrap_or((None, None));
    let mut candidates = Vec::new();
    if let Some(skills) = manifest_skills {
        let trimmed = skills.trim().trim_start_matches("./").trim_end_matches('/');
        if !trimmed.is_empty() && trimmed != "." {
            candidates.push(root.join(trimmed));
        }
    }
    for rel in [".claude/skills", ".agents/skills", "skills"] {
        candidates.push(root.join(rel));
    }
    for dir in candidates {
        if !dir.is_dir() {
            continue;
        }
        if is_skill_dir(&dir) || !bundle_skill_dirs(&dir).is_empty() {
            return Some((dir, plugin_name));
        }
    }
    None
}

fn populate_staging(src: &Path, dest: &Path) -> Result<()> {
    fs::create_dir_all(dest)?;
    if is_skill_dir(src) || src.join("mcp.toml").is_file() {
        copy_source_tree(src, dest)?;
    } else {
        let subs = bundle_skill_dirs(src);
        if !subs.is_empty() {
            for (name, dir) in subs {
                copy_source_tree(&dir, &dest.join(name))?;
            }
        } else if let Some((skills_root, _)) = nested_skill_collection(src) {
            if is_skill_dir(&skills_root) {
                copy_source_tree(&skills_root, dest)?;
            } else {
                for (name, dir) in bundle_skill_dirs(&skills_root) {
                    copy_source_tree(&dir, &dest.join(name))?;
                }
            }
        } else if let Some(manifest) = repo_mcp_manifest(src) {
            fs::write(dest.join("mcp.toml"), manifest)?;
        } else {
            return Err(CoreError::msg("package must contain SKILL.md or mcp.toml"));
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
    if let Err(err) = populate_staging(&src, &temp) {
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
    let default_name = plugin_default_name(&src);
    Ok(StagedPackage {
        dir: temp,
        kind,
        digest,
        commit: None,
        default_name,
    })
}

/// Stage a multi-skill bundle assembled from separate skill directories
/// (skills that an agent keeps scattered in its skills folder).
pub fn stage_skill_dirs(skills: &[(String, PathBuf)], cache_dir: &Path) -> Result<StagedPackage> {
    let temp = unique_temp_dir(cache_dir, "stage")?;
    for (name, dir) in skills {
        if let Err(err) = copy_source_tree(dir, &temp.join(name)) {
            let _ = fs::remove_dir_all(&temp);
            return Err(err);
        }
    }
    let digest = match digest_dir(&temp) {
        Ok(digest) => digest,
        Err(err) => {
            let _ = fs::remove_dir_all(&temp);
            return Err(err);
        }
    };
    Ok(StagedPackage {
        dir: temp,
        kind: PackageKind::Skill,
        digest,
        commit: None,
        default_name: None,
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
    let mut clone = crate::process::git();
    clone.arg("clone").arg("--depth").arg("1");
    if let Some(git_ref) = git_ref {
        clone.arg("--branch").arg(git_ref);
    }
    clone.arg("--").arg(&url).arg(&clone_dir);
    if let Err(err) = run_command(clone, "git clone") {
        let _ = fs::remove_dir_all(&temp);
        return Err(err);
    }
    let commit = run_command(
        {
            let mut cmd = crate::process::git();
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
    let default_name = plugin_default_name(&content_src);
    let staging = temp.join("pkg");
    let copy_result = populate_staging(&content_src, &staging);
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
        default_name,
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
        let mut clone = crate::process::git();
        clone
            .arg("clone")
            .arg("--bare")
            .arg("--filter=blob:none")
            .arg("--")
            .arg(&url)
            .arg(&repo_dir);
        if let Err(err) = run_command(clone, "git clone --bare") {
            let _ = fs::remove_dir_all(&repo_dir);
            return Err(err);
        }
    } else {
        let mut fetch = crate::process::git();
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

    let mut list = crate::process::git();
    list.arg("-C")
        .arg(&repo_dir)
        .arg("for-each-ref")
        .arg("refs/tags")
        .arg("--format=%(refname:short)%09%(creatordate:unix)");
    let output = run_command(list, "git for-each-ref")?;
    let mut rows: Vec<(String, i64)> = Vec::new();
    for line in output.lines() {
        let mut fields = line.splitn(2, '\t');
        let version = fields.next().unwrap_or("").trim().to_string();
        if version.is_empty() {
            continue;
        }
        let timestamp = fields
            .next()
            .and_then(|s| s.trim().parse::<i64>().ok())
            .unwrap_or(0);
        rows.push((version, timestamp));
    }
    rows.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| b.0.cmp(&a.0)));
    let latest = rows
        .iter()
        .find(|(version, _)| !version.contains('-'))
        .or_else(|| rows.first())
        .map(|(version, _)| version.clone());
    Ok(latest)
}
