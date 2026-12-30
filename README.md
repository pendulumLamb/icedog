<div align="center">
  <img src="docs/assets/logo.webp" alt="icydog logo" width="112" />
  <h1>icydog</h1>
  <p><strong>One home for every coding agent's skills and MCP servers.</strong></p>
  <p>Install once into a central store, route through <code>Package → Config → Agent</code>,<br/>and manage all 13 local coding agents on a visual canvas.</p>
</div>

<p align="center">
  <a href="https://icydog.wylong.uno"><img alt="Website" src="https://img.shields.io/badge/website-icydog.wylong.uno-2563eb?style=flat-square" /></a>
  <img alt="Platforms" src="https://img.shields.io/badge/platform-Windows%20%7C%20macOS-111827?style=flat-square" />
  <img alt="Rust" src="https://img.shields.io/badge/Rust-2024-dea584?style=flat-square&logo=rust&logoColor=white" />
  <img alt="Tauri" src="https://img.shields.io/badge/Tauri-2-24C8DB?style=flat-square" />
  <img alt="Vue" src="https://img.shields.io/badge/Vue-3-42b883?style=flat-square&logo=vuedotjs&logoColor=white" />
  <a href="LICENSE"><img alt="Apache License 2.0" src="https://img.shields.io/badge/license-Apache--2.0-2563eb?style=flat-square" /></a>
</p>

<p align="center">
  <strong>English</strong> · <a href="./README.zh-CN.md">简体中文</a> · <a href="./README.zh-TW.md">繁體中文</a> · <a href="./README.ja.md">日本語</a>
</p>

<p align="center">
  <a href="https://icydog.wylong.uno"><strong>Website</strong></a> ·
  <a href="#installation"><strong>Download</strong></a> ·
  <a href="docs/development.md"><strong>Documentation</strong></a>
</p>

![icydog desktop application](docs/assets/app.webp)

## Why icydog

Coding agents each keep their own copy of skills and MCP servers under different directories and file formats. Installing the same skill or MCP server five times wastes disk space, drifts out of sync, and leaves stray links and config entries behind.

icydog keeps a single copy of every package in a central store and treats everything else as a projection:

```text
Package (content snapshot) ──▶ Config (atomic switch) ──▶ Agent (global / project)
```

Skills are linked from the store with directory links. MCP servers are merged into each client's native config format, and only icydog-managed entries are ever touched.

## Features

- **One package store** — Import skills (`SKILL.md`) and MCP servers (`mcp.toml`) from local folders, git/GitHub repositories, or a launch command such as `npx -y tavily-mcp`. Multi-skill repositories are grouped into a single package, remote imports pick the latest stable tag, and re-importing updates in place.
- **Atomic configs** — A config belongs to exactly one package, can be enabled or disabled, and can be bound to any number of agents. Skill configs can toggle individual skills; an MCP package always has a single config named after the package.
- **Visual control plane** — A Tauri v2 + Vue 3 desktop app renders packages, configs, and agents as a node graph. Drag from a node handle to bind, inspect status in the side panel, watch managed artifacts update on apply, and see external `state.toml` edits refresh automatically.
- **13 supported agents** — Claude Code, Kimi Code, Codex, Gemini CLI, Grok Build, OpenCode, Hermes Agent, Pi, MiniMax Code, DeepSeek Harness, Antigravity, Oh My Pi, and ZCode. Each client gets its native MCP format: JSON, JSONC, TOML, YAML, or DeepSeek Harness profile patches.
- **Adopt existing setups** — A connected agent calls `refresh` on request. It checks all detected global agents, adopts existing global skills and MCP entries into packages and configs, classifies skills by `.skill-lock.json`, GitHub repository contents, or shared name prefixes, and detects the original repository of MCP entries via npm / PyPI metadata. Skills containing Git metadata, links or unreadable entries stay in place.
- **Project-level agents** — Bind a config to a folder once. icydog applies it to Claude Code and Kimi Code if they have opened that folder, and to Codex if you have explicitly trusted it.
- **Safe by construction** — Existing unmanaged entries are never overwritten; conflicts are reported as `conflict`. Apply is idempotent, removes stale managed artifacts, leaves config files untouched when nothing changed, and preserves comments and unmanaged content.
- **Built-in MCP server** — The desktop registers icydog MCP only with the agents you select. User edits to an existing entry are preserved and reported as conflicts.
- **CLI parity** — Every operation is implemented once in `crates/core` and shared by the desktop app, the `icydog` CLI, and the MCP server.
- **Plugin shortcuts and recovery** — Toggle supported native plugins from the agent drawer. In Settings, **Restore all configs** keeps distributed skills as ordinary directories and removes managed MCP entries. **Uninstall cleanup** restores the original items and plugin settings in each client and removes items distributed later.

## Supported agents

| Agent | Global skills & MCP | Project skills & MCP | Native plugin toggles |
| --- | :---: | :---: | :---: |
| Claude Code | ✅ | ✅ | ✅ |
| Kimi Code | ✅ | ✅ | ✅ |
| Codex | ✅ | ✅ | ✅ |
| Gemini CLI | ✅ | — | ✅ |
| Grok Build | ✅ | — | — |
| OpenCode | ✅ | — | ✅ |
| Hermes Agent | ✅ | — | ✅ |
| Pi | ✅ | — | ✅ |
| MiniMax Code | ✅ | — | — |
| DeepSeek Harness | ✅ | — | — |
| Antigravity | ✅ | — | — |
| Oh My Pi | ✅ | — | ✅ |
| ZCode | ✅ | — | ✅ |

**Codex plugins** — Open the global Codex node to search account and local plugins by name or ID. The count excludes built-in components, runtime tools, automatic background plugins and cached downloads. Sound appears when Codex reports it as installed, even if the service marks it as a default app.

- Account plugins show their enabled or disabled status in icydog. Use Codex to change their status, install plugins or remove them.
- Local switches save immediately to the existing `plugins."name@marketplace".enabled` setting. Start a new chat or restart Codex if needed. Project and workspace policies may override your preferences.

When you open the node or retry, icydog asks Codex for installed plugins. If the request fails, you can still manage local switches. **Count unavailable** means the account list could not be verified. Follow the message about the CLI, sign-in or network and choose **Retry loading plugins**.

For Codex, icydog checks only your user config at `$CODEX_HOME/config.toml` (default `~/.codex/config.toml`). The project’s `[projects."<path>"]` section must contain `trust_level = "trusted"`. icydog never grants trust. In a trusted project, it links skills under `.agents/skills/` and writes MCP entries to `.codex/config.toml`.

The project’s `projectClients` field lists eligible clients. If none qualify, icydog keeps the binding and marks the project `pending`. Open the folder in Claude Code or Kimi Code, or trust it in Codex, then click **Apply**. If icydog cannot read or parse a client’s project records, it preserves that client’s managed links and MCP entries.

Global agents are detected automatically. See [docs/development.md](docs/development.md) for all client paths and file formats.

## Installation

[Download icydog for Windows or macOS](https://icydog.wylong.uno/en#download). Version 0.1.1 is the first build under the new name. It stores data in `~/.icydog` and does not automatically migrate settings from the previous release.

| Platform | Architecture | Installer |
| --- | --- | --- |
| Windows | x64 | [`icydog_0.1.10_x64-setup.exe`](https://icydog-downloads.wylong.uno/download/v0.1.10/icydog_0.1.10_x64-setup.exe) |
| macOS | Universal (Apple Silicon + Intel) | [`icydog_0.1.10_universal.dmg`](https://icydog-downloads.wylong.uno/download/v0.1.10/icydog_0.1.10_universal.dmg) |

SHA-256 checksums: [`SHA256SUMS.txt`](https://icydog-downloads.wylong.uno/download/v0.1.10/SHA256SUMS.txt).

Install v0.1.8 manually once if you use an older version. After that, the desktop app checks for stable updates at startup and under Settings → General. Save your work and close connected agents before choosing Install and restart. The app verifies the signed version and package before installing.

> Windows installers lack Authenticode signing. macOS builds lack Developer ID signing and notarization. Compare the SHA-256 checksum before opening a manual download.

Windows requires [WebView2](https://developer.microsoft.com/microsoft-edge/webview2/) (preinstalled on Windows 11 and current Windows 10).

### Build from source

Requirements: Rust stable (MSVC on Windows, Xcode Command Line Tools on macOS), Node.js 20+, and pnpm 10+.

```bash
# Desktop development
cd apps/desktop
pnpm install
pnpm tauri dev

# Production installer
pnpm tauri build
```

Run tests and type checks before contributing:

```bash
cargo test --workspace
cd apps/desktop && pnpm build
```

## Quick start

The desktop app follows the host OS for window controls, shortcuts and path examples. The examples below use `~` for your home directory.

| System | Default configuration directory | Open with | Shell |
| --- | --- | --- | --- |
| Windows | `%USERPROFILE%\.icydog` | File Explorer | PowerShell |
| macOS | `~/.icydog` | Finder | Terminal |

1. **Open Agent guide** and select **Connect** next to a global agent. Quit and reopen that client after connecting or upgrading.
2. **Copy the prompt** into the connected agent’s chat. Ask it to use icydog’s `refresh` tool to organize skills and MCP entries across all detected global agents. The graph updates automatically. **Apply** only syncs existing bindings.
3. **Add packages.** Right-click the canvas to import a local folder, a GitHub repository, or a launch command. Skills and MCP servers are stored once under `~/.icydog/store/`.
4. **Connect a config.** Importing an MCP package creates a config with the same name. For a skill package, create a config first. Drag from the config to a global agent or project to bind it.

On Windows, launching the same configuration center again brings its existing window forward. Before importing your first package, you can select an agent on the welcome screen to inspect its plugins. New nodes avoid existing nodes and preserve manual positions where possible.

Unbound agents and agents with all configs disabled are valid. Before updating an MCP package, icydog checks its targets. If a project is offline or a matching entry has been edited, restore access or resolve the conflict and retry **Update package**. Choose another package name if its directory is already in use.

Codex discovery checks `~/.agents/skills/` and `$CODEX_HOME/skills/` (default `~/.codex/skills/`). Shared skills link back in place. Built-ins, hidden folders, links and duplicate names across both roots are skipped.

On Windows, leave the launch option selected and choose Finish to open icydog. Import, update and agent discovery run helper commands in the background. **Update package** fetches the latest content and syncs bound agents. This action is available for repositories and independent local source folders. **Diagnose** checks without writing. Select **Reapply and recheck** to sync enabled configurations and review remaining issues.

Agent discovery repairs overlapping or reversed connections. Use **Arrange nodes** to reset the three columns. A paused MCP configuration keeps its bindings and removes managed entries from client files. If an open client still lists its old tools, reconnect MCP or restart the client. Agent discovery leaves Codex Desktop’s bundled `node_repl` alone. An unchanged, verified automatic takeover from a previous release is returned to Codex on agent discovery.

## Uninstalling icydog

Quit all agents first. Version 0.1.3 adds **Uninstall cleanup** in Settings. If you use `ICYDOG_HOME` or custom client directories, run cleanup in the same environment.

- **Windows** — Uninstall icydog from **Settings → Apps → Installed apps**. The uninstaller asks for confirmation and runs cleanup before removing the app. In-place updates and reinstalls skip cleanup.
- **macOS** — In icydog, open **Settings → Uninstall cleanup → Review uninstall cleanup** and choose **Clean up and quit**. After the app quits, move `icydog.app` from Applications to the Trash in Finder. Dragging it to the Trash alone skips cleanup.

Cleanup restores skills and MCP entries adopted by Agent discovery to their original global clients. It clears bindings and removes managed skill links, MCP registrations (including icydog itself), and marked project Git exclusions.

For each native plugin you toggled through icydog v0.1.3 or later, cleanup restores its enabled or disabled state from before the first toggle. It skips plugins that are gone or already in their original state. It never removes plugins.

For DeepSeek Harness, cleanup checks each profile separately. Agent discovery leaves the original server alone if profiles disagree or a profile is missing the entry.

**To keep using skills or MCP servers added through icydog, configure them yourself in each client after uninstalling.**

After cleanup the local `uninstalled-<timestamp>/` backup remains inactive. To start again, open **Agent guide**, reconnect an agent and set up your configs.

Older versions may lack records of the original clients, so only identifiable originals can be restored. If cleanup reports a conflict or a write error, fix it and retry before removing the app.

When you upgrade from `icedog`, icydog checks for stale self-registrations named `icedog` or `icydog-icedog`. It removes only entries that match the old registration and point to a missing executable. Custom entries with the same name are preserved.

## How it works

```mermaid
flowchart LR
  subgraph Store[Central store]
    P[Package snapshot]
  end
  subgraph Routing[Atomic routing]
    C[Config]
  end
  P -->|select| C
  C -->|apply| A[Global agent]
  C -->|apply| J[Project agent]
```

- **State:** `~/.icydog/state.toml` stores packages, configs, agents, and bindings; `~/.icydog/ui-layout.json` stores canvas positions only.
- **Content:** `~/.icydog/store/<package>/` holds one snapshot per package. Skills are linked into each target; MCP servers are rendered into each client's native config.
- **Managed entries:** Skill links must point into the store, and MCP keys starting with `icydog-` (plus the reserved `icydog` self entry) belong to icydog. Everything else is user content and is preserved verbatim.
- Open **Settings → General → Configuration center** to check the build type, active directory and its source. Release builds default to `~/.icydog` and debug builds to `~/.icydog-dev`. Set `ICYDOG_HOME` to override that path. Debug builds sandbox global writes unless you set `ICYDOG_ALLOW_REAL_TARGETS=1`. Project writes still go to the selected folder.
- **Conflicts & errors:** A pre-existing unmanaged skill or MCP entry with the same name is reported as a conflict and never overwritten. Apply errors keep the saved state, surface in the UI and `apply_errors`, and are logged under `~/.icydog/logs/`.

## CLI and MCP

The desktop app and CLI share the same binary core and state directory:

```text
icydog add <path-or-git-url> [--name <name>] [--path <subpath>]
icydog package list | delete <package>
icydog config create <name> <package> | enable <name> | disable <name> | delete <name>
icydog agent list | add --project <path> | bind <agent-id> <config> | unbind <agent-id> <config>
icydog apply [--agent <agent-id>]
icydog status [--json]
icydog doctor [--fix] [--json]
icydog mcp
```

`icydog mcp` starts a stdio server. Only an enabled global agent with a matching desktop registration can run `refresh`. Direct CLI scans are unavailable.

## Documentation

- [Website](https://icydog.wylong.uno)
- [Development guide](docs/development.md) — architecture, disk layout, write rules, client adapters, and the complete CLI/MCP reference
- [AGENTS.md](AGENTS.md) — contributor and coding-agent conventions
- [Releases](https://icydog.wylong.uno/en#download) — prebuilt Windows and macOS installers

## Contributing

Please open pull requests from a topic branch into `dev`. Only release PRs from the local `dev` branch may target `main`. Read the [contribution and CI guide](CONTRIBUTING.md) before submitting.

Issues and pull requests are welcome. Keep business logic in `crates/core` so the CLI, desktop app, and MCP server stay in sync, add integration tests in `crates/core/tests/flow.rs` for behavior changes, and run `cargo test --workspace` plus `pnpm build` before submitting.

## License

icydog is licensed under the [Apache License, Version 2.0](LICENSE).

<div align="center">
  <sub>Built with Rust, Tauri, and Vue. <a href="https://icydog.wylong.uno">icydog.wylong.uno</a></sub>
</div>
