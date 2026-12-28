use clap::{Parser, Subcommand};
use icydog_core::adapters::AdapterEnv;
use icydog_core::ops;
use std::error::Error;
use std::process::Command;

#[derive(Parser)]
#[command(name = "icydog", version, about = "Local agent skill and MCP console")]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Import a skill or MCP package from a local directory or git repository (latest version)
    Add {
        source: String,
        #[arg(long)]
        name: Option<String>,
        #[arg(long)]
        path: Option<String>,
    },
    /// Package operations
    Package {
        #[command(subcommand)]
        command: PackageCommand,
    },
    /// Atomic config operations
    Config {
        #[command(subcommand)]
        command: ConfigCommand,
    },
    /// Agent operations
    Agent {
        #[command(subcommand)]
        command: AgentCommand,
    },
    /// Apply current state to agent configs
    Apply {
        #[arg(long)]
        agent: Option<String>,
    },
    /// Show current graph/status
    Status {
        #[arg(long)]
        json: bool,
    },
    /// Check drift and conflicts, optionally fix them
    Doctor {
        #[arg(long)]
        fix: bool,
        #[arg(long)]
        json: bool,
    },
    /// Launch the desktop app
    Ui,
    /// Re-detect global agents and adopt unmanaged skills / MCP entries (classified via their source repos)
    Refresh,
    /// Run as a stdio MCP server so agents can inspect and organize icydog
    Mcp,
}

#[derive(Subcommand)]
enum PackageCommand {
    List,
    Delete { package: String },
}

#[derive(Subcommand)]
enum ConfigCommand {
    Create { name: String, package: String },
    Enable { name: String },
    Disable { name: String },
    Rename { name: String, new_name: String },
    Skill {
        name: String,
        skill: String,
        #[arg(long)]
        disable: bool,
    },
    Delete { name: String },
}

#[derive(Subcommand)]
enum AgentCommand {
    List,
    Add {
        #[arg(long)]
        project: String,
    },
    Bind { agent_id: String, config: String },
    Unbind { agent_id: String, config: String },
    Delete { agent_id: String },
}

fn kind_label(kind: icydog_core::model::PackageKind) -> &'static str {
    match kind {
        icydog_core::model::PackageKind::Skill => "skill",
        icydog_core::model::PackageKind::Mcp => "mcp",
    }
}

fn print_snapshot(snapshot: &icydog_core::model::GraphSnapshot) {
    println!("Packages ({}):", snapshot.packages.len());
    for pkg in &snapshot.packages {
        let digest = pkg.digest.strip_prefix("sha256:").unwrap_or(&pkg.digest);
        let short: String = digest.chars().take(12).collect();
        println!(
            "  {} [{}] digest={} - {}",
            pkg.name,
            kind_label(pkg.kind),
            short,
            pkg.source_label
        );
    }
    println!("Configs ({}):", snapshot.configs.len());
    for cfg in &snapshot.configs {
        let disabled = if cfg.disabled_skills.is_empty() {
            String::new()
        } else {
            format!(" disabled_skills={}", cfg.disabled_skills.join(","))
        };
        println!(
            "  {} -> {} [{}{}] agents={}",
            cfg.name,
            cfg.package,
            if cfg.enabled { "enabled" } else { "disabled" },
            disabled,
            cfg.agent_count
        );
    }
    println!("Agents ({}):", snapshot.agents.len());
    for agent in &snapshot.agents {
        println!(
            "  {} [{}] configs={} {}",
            agent.id.strip_prefix("agent:").unwrap_or(&agent.id),
            agent.status,
            agent.configs.join(","),
            agent.label
        );
        if let Some(message) = &agent.message {
            println!("    - {message}");
        }
    }
    if !snapshot.diagnostics.is_empty() {
        println!("Diagnostics:");
        for diag in &snapshot.diagnostics {
            println!("  [{}] {}", diag.level, diag.message);
        }
    }
}

fn print_apply(report: &ops::ApplyReport) -> bool {
    for item in &report.changed {
        println!("changed: {item}");
    }
    for error in &report.errors {
        eprintln!("error: {error}");
    }
    report.errors.is_empty()
}

fn launch_ui() -> Result<(), Box<dyn Error>> {
    let exe_name = if cfg!(windows) {
        "icydog-desktop.exe"
    } else {
        "icydog-desktop"
    };
    let mut candidates = Vec::new();
    if let Ok(path) = std::env::var("ICYDOG_DESKTOP") {
        candidates.push(path.into());
    }
    if let Ok(current) = std::env::current_exe()
        && let Some(dir) = current.parent()
    {
        candidates.push(dir.join(exe_name));
        if let Some(parent) = dir.parent() {
            candidates.push(parent.join("debug").join(exe_name));
            candidates.push(parent.join("release").join(exe_name));
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        candidates.push(cwd.join("target/debug").join(exe_name));
        candidates.push(cwd.join("target/release").join(exe_name));
    }
    #[cfg(target_os = "macos")]
    {
        let mut roots = vec![std::path::PathBuf::from("/Applications")];
        if let Some(home) = std::env::var_os("HOME") {
            roots.push(std::path::PathBuf::from(home).join("Applications"));
        }
        for root in roots {
            for name in ["icydog", "icydog-desktop"] {
                candidates.push(root.join("icydog.app/Contents/MacOS").join(name));
            }
        }
    }
    for candidate in candidates {
        if candidate.is_file() {
            Command::new(candidate).spawn()?;
            return Ok(());
        }
    }
    Err("desktop executable not found; build it with `pnpm tauri build` or set ICYDOG_DESKTOP".into())
}

fn run() -> Result<(), Box<dyn Error>> {
    let cli = Cli::parse();
    let env = AdapterEnv::current();
    icydog_core::logging::init(&env.paths);
    match cli.command {
        Commands::Add {
            source,
            name,
            path,
        } => {
            let outcome = ops::import_package(&env, &source, name, path)?;
            if let Some(existing) = &outcome.already_imported_into {
                println!("Related skill already imported into {existing}.");
            } else {
                println!("Imported latest package content.");
            }
            print_snapshot(&outcome.snapshot);
        }
        Commands::Package { command } => match command {
            PackageCommand::List => {
                let snapshot = ops::get_graph(&env)?;
                for pkg in &snapshot.packages {
                    println!(
                        "{} [{}] {}",
                        pkg.name,
                        kind_label(pkg.kind),
                        pkg.source_label
                    );
                }
            }
            PackageCommand::Delete { package } => {
                let snapshot = ops::delete_package(&env, &package)?;
                print_snapshot(&snapshot);
            }
        },
        Commands::Config { command } => match command {
            ConfigCommand::Create { name, package } => {
                let snapshot = ops::create_config(&env, &name, &package)?;
                print_snapshot(&snapshot);
            }
            ConfigCommand::Enable { name } => {
                let snapshot = ops::set_config_enabled(&env, &name, true)?;
                print_snapshot(&snapshot);
            }
            ConfigCommand::Disable { name } => {
                let snapshot = ops::set_config_enabled(&env, &name, false)?;
                print_snapshot(&snapshot);
            }
            ConfigCommand::Rename { name, new_name } => {
                let snapshot = ops::rename_config(&env, &name, &new_name)?;
                print_snapshot(&snapshot);
            }
            ConfigCommand::Skill {
                name,
                skill,
                disable,
            } => {
                let snapshot = ops::set_config_skill_enabled(&env, &name, &skill, !disable)?;
                print_snapshot(&snapshot);
            }
            ConfigCommand::Delete { name } => {
                let snapshot = ops::delete_config(&env, &name)?;
                print_snapshot(&snapshot);
            }
        },
        Commands::Agent { command } => match command {
            AgentCommand::List => {
                let snapshot = ops::get_graph(&env)?;
                for agent in &snapshot.agents {
                    println!(
                        "{} | {} | [{}] configs={} | {}",
                        agent.id.strip_prefix("agent:").unwrap_or(&agent.id),
                        agent.label,
                        agent.status,
                        agent.configs.join(","),
                        agent.target.as_deref().unwrap_or("-")
                    );
                    if let Some(message) = &agent.message {
                        println!("    - {message}");
                    }
                }
            }
            AgentCommand::Add { project } => {
                let snapshot = ops::add_project_agent(&env, &project)?;
                print_snapshot(&snapshot);
            }
            AgentCommand::Bind { agent_id, config } => {
                let snapshot = ops::bind_agent_config(&env, &agent_id, &config)?;
                print_snapshot(&snapshot);
            }
            AgentCommand::Unbind { agent_id, config } => {
                let snapshot = ops::unbind_agent_config(&env, &agent_id, &config)?;
                print_snapshot(&snapshot);
            }
            AgentCommand::Delete { agent_id } => {
                let snapshot = ops::delete_agent(&env, &agent_id)?;
                print_snapshot(&snapshot);
            }
        },
        Commands::Apply { agent } => {
            let report = match agent {
                Some(agent_id) => ops::apply_agent_by_id(&env, &agent_id)?,
                None => ops::apply_all(&env)?,
            };
            let ok = print_apply(&report);
            if report.changed.is_empty() && report.errors.is_empty() {
                println!("Already up to date.");
            }
            if !ok {
                return Err("apply finished with errors".into());
            }
        }
        Commands::Status { json } => {
            let snapshot = ops::get_graph(&env)?;
            if json {
                println!("{}", serde_json::to_string_pretty(&snapshot)?);
            } else {
                print_snapshot(&snapshot);
            }
        }
        Commands::Doctor { fix, json } => {
            let report = ops::doctor(&env, fix)?;
            if json {
                println!("{}", serde_json::to_string_pretty(&report)?);
            } else {
                if report.diagnostics.is_empty() {
                    println!("No diagnostics.");
                }
                for diag in &report.diagnostics {
                    println!("[{}] {}", diag.level, diag.message);
                }
                for item in &report.changed {
                    println!("fixed: {item}");
                }
                for error in &report.errors {
                    eprintln!("error: {error}");
                }
            }
            if !report.errors.is_empty() {
                return Err("doctor finished with errors".into());
            }
        }
        Commands::Ui => launch_ui()?,
        Commands::Refresh => {
            let snapshot = ops::refresh_agents(&env)?;
            print_snapshot(&snapshot);
        }
        Commands::Mcp => icydog_core::mcp::serve(&env)?,
    }
    Ok(())
}

fn main() {
    if let Err(err) = run() {
        tracing::error!("{err}");
        eprintln!("error: {err}");
        std::process::exit(1);
    }
}
