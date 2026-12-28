use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// state.toml 结构版本：修改 `State` / 子结构时必须 +1，并在 `state.rs` 保留旧格式迁移。
pub const SCHEMA_VERSION: u32 = 4;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum PackageKind {
    #[default]
    Skill,
    Mcp,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum PackageSource {
    Local {
        path: String,
    },
    Github {
        repo: String,
        #[serde(default = "default_subpath")]
        path: String,
    },
    Git {
        url: String,
        #[serde(default = "default_subpath")]
        path: String,
    },
    Command {
        command: String,
    },
}

fn default_subpath() -> String {
    ".".to_string()
}

impl PackageSource {
    pub fn subpath(&self) -> &str {
        match self {
            PackageSource::Local { .. } | PackageSource::Command { .. } => ".",
            PackageSource::Github { path, .. } | PackageSource::Git { path, .. } => path,
        }
    }

    pub fn label(&self) -> String {
        match self {
            PackageSource::Local { path } => format!("local: {path}"),
            PackageSource::Github { repo, path } => {
                if path == "." {
                    format!("github: {repo}")
                } else {
                    format!("github: {repo}/{path}")
                }
            }
            PackageSource::Git { url, path } => {
                if path == "." {
                    format!("git: {url}")
                } else {
                    format!("git: {url}/{path}")
                }
            }
            PackageSource::Command { command } => format!("cmd: {command}"),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Package {
    pub kind: PackageKind,
    pub source: PackageSource,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub commit: Option<String>,
    #[serde(default)]
    pub digest: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Config {
    pub package: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub disabled_skills: Vec<String>,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum AgentScope {
    Global,
    Project,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Agent {
    pub client: String,
    pub scope: AgentScope,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    #[serde(default)]
    pub configs: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct State {
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
    #[serde(default)]
    pub packages: BTreeMap<String, Package>,
    #[serde(default)]
    pub configs: BTreeMap<String, Config>,
    #[serde(default)]
    pub agents: BTreeMap<String, Agent>,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub ignored_agents: BTreeSet<String>,
    /// Apply errors from the last `save_and_apply`; transient, never persisted.
    #[serde(skip)]
    pub apply_errors: Vec<String>,
}

fn default_schema_version() -> u32 {
    SCHEMA_VERSION
}

impl Default for State {
    fn default() -> Self {
        Self {
            schema_version: SCHEMA_VERSION,
            packages: BTreeMap::new(),
            configs: BTreeMap::new(),
            agents: BTreeMap::new(),
            ignored_agents: BTreeSet::new(),
            apply_errors: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GraphSnapshot {
    pub packages: Vec<PackageNode>,
    pub configs: Vec<ConfigNode>,
    pub agents: Vec<AgentNode>,
    pub edges: Vec<GraphEdge>,
    pub diagnostics: Vec<Diagnostic>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub apply_errors: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PackageNode {
    pub id: String,
    pub name: String,
    pub kind: PackageKind,
    pub source_label: String,
    pub digest: String,
    pub commit: Option<String>,
    pub skill_names: Vec<String>,
    pub skill_descriptions: BTreeMap<String, String>,
    pub config_count: usize,
    pub reference_count: usize,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConfigNode {
    pub id: String,
    pub name: String,
    pub package: String,
    pub package_kind: PackageKind,
    pub enabled: bool,
    pub disabled_skills: Vec<String>,
    pub agent_count: usize,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentNode {
    pub id: String,
    pub label: String,
    pub client: String,
    pub client_label: String,
    pub scope: AgentScope,
    pub target: Option<String>,
    pub write_target: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub project_clients: Vec<String>,
    pub configs: Vec<String>,
    pub status: String,
    pub message: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GraphEdge {
    pub id: String,
    pub source: String,
    pub target: String,
    pub kind: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Diagnostic {
    pub level: String,
    pub message: String,
}
