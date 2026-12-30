<div align="center">
  <img src="docs/assets/logo.webp" alt="icydog logo" width="112" />
  <h1>icydog</h1>
  <p><strong>本地 Coding Agent 的 Skill 与 MCP 集中控制台。</strong></p>
  <p>内容只安装一次到中央 store，按「包 → 配置 → Agent」三层关系分发，<br/>在可视化画布里统一管理本机 13 个 Coding Agent。</p>
</div>

<p align="center">
  <a href="https://icydog.wylong.uno"><img alt="官网" src="https://img.shields.io/badge/website-icydog.wylong.uno-2563eb?style=flat-square" /></a>
  <img alt="平台" src="https://img.shields.io/badge/platform-Windows%20%7C%20macOS-111827?style=flat-square" />
  <img alt="Rust" src="https://img.shields.io/badge/Rust-2024-dea584?style=flat-square&logo=rust&logoColor=white" />
  <img alt="Tauri" src="https://img.shields.io/badge/Tauri-2-24C8DB?style=flat-square" />
  <img alt="Vue" src="https://img.shields.io/badge/Vue-3-42b883?style=flat-square&logo=vuedotjs&logoColor=white" />
  <a href="LICENSE"><img alt="Apache License 2.0" src="https://img.shields.io/badge/license-Apache--2.0-2563eb?style=flat-square" /></a>
</p>

<p align="center">
  <a href="./README.md">English</a> · <strong>简体中文</strong> · <a href="./README.zh-TW.md">繁體中文</a> · <a href="./README.ja.md">日本語</a>
</p>

<p align="center">
  <a href="https://icydog.wylong.uno"><strong>官网</strong></a> ·
  <a href="#安装"><strong>下载</strong></a> ·
  <a href="docs/development.md"><strong>文档</strong></a>
</p>

![icydog 桌面端](docs/assets/app.webp)

## 为什么是 icydog

各个 Coding Agent 都把自己的 skill 和 MCP 服务放在不同目录、用不同格式保存。同一个 skill 或 MCP 在五个客户端里各装一份，既占空间又容易失步，卸载时还会留下失效链接和配置项。

icydog 把每个包的内容只在中央 store 保存一份，其余都是投影：

```text
包（内容快照） ──▶ 配置（原子开关） ──▶ Agent（全局 / 项目）
```

skill 通过目录链接分发到各客户端；MCP 合并写入各客户端原生配置格式，icydog 只增删改自己管理的条目。

## 能力

- **统一的包仓库** — 支持从本地目录、git / GitHub 仓库或启动命令（如 `npx -y tavily-mcp`）导入 skill（`SKILL.md`）与 MCP（`mcp.toml`）。多 skill 仓库自动归为一个包，远程来源默认取最新稳定 tag，重复导入原地更新。
- **原子配置** — 一个配置只对应一个包，可启用/停用，可绑定多个 Agent。skill 配置可逐个开关具体 skill；MCP 包只有一个与包同名的配置。
- **可视化控制台** — Tauri v2 + Vue 3 桌面端把包、配置、Agent 画成节点连线图。从节点尾巴拖线即可绑定，右侧抽屉查看状态，apply 后实时看到托管产物变化；外部修改 `state.toml` 时画布自动刷新。
- **支持 13 个 Agent** — Claude Code、Kimi Code、Codex、Gemini CLI、Grok Build、OpenCode、Hermes Agent、Pi、MiniMax Code、DeepSeek Harness、Antigravity、Oh My Pi、ZCode；按客户端原生格式写入 JSON、JSONC、TOML、YAML 或 DeepSeek Harness profile。
- **接管已有配置** — 已绑定的 Agent 按指令调用 `refresh`，检查所有检测到的本机全局 Agent，把已有全局 skill 与 MCP 条目导入为包和配置，并按 `.skill-lock.json`、GitHub 仓库内容或名称前缀归类 skill；MCP 条目通过 npm / PyPI 元数据反查来源仓库。含 Git 元数据、链接或无法读取内容的 skill 留在原处。
- **项目级 Agent** — 一个项目只需绑定一次配置。Claude Code 和 Kimi Code 需各自打开过该目录，Codex 则需你明确信任该项目。
- **只动托管内容** — 已有同名非托管条目绝不覆盖，记为 `conflict`。apply 幂等并清理多余的托管产物；托管内容没变化时不重写配置文件，未托管条目、注释和其他字段原样保留。
- **内置 MCP 服务** — 通过「整理指南」选择要绑定 icydog MCP 的 Agent。手动更改过的同名条目会保留并提示冲突。
- **CLI 能力对齐** — 所有操作只在 `crates/core` 实现一次，桌面端、`icydog` CLI 与 MCP 工具共享同一份逻辑与文件锁。
- **插件开关与配置还原** — 在 Agent 抽屉中启停受支持的原生插件。设置里的「还原所有配置」会将已分发的 Skill 保留为实体目录，并移除托管 MCP 条目。「卸载前清理」会在原客户端恢复接管前的内容和插件原有的启停状态，移除后来分发的配置。

## 支持的 Agent

| Agent | 全局 skill / MCP | 项目 skill / MCP | 原生插件开关 |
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

**Codex 插件** — 点击全局 Codex 节点，按名称或 ID 搜索账号插件与本地插件。内置组件、运行时工具、默认后台插件和仅有缓存的条目不计入。Sound 即使由服务默认分发，也只在 Codex 确认已安装时显示。

- 账号插件的启停状态在 icydog 中只读。请在 Codex 中切换状态、安装或移除插件。
- 本地开关会立即写入用户配置中已有的 `plugins."名称@市场".enabled`，无需点击「应用」。必要时新建会话或重启 Codex。项目或工作区策略可能覆盖用户设置。

打开节点或重试时，icydog 向 Codex 查询已安装的插件。查询失败时仍可管理本地开关。「数量未知」表示无法核实账号清单。按提示检查 CLI、登录状态或网络后，点击「重新读取插件」。

icydog 只读取 Codex 用户级配置 `$CODEX_HOME/config.toml`（默认 `~/.codex/config.toml`）来判断信任状态。该目录对应的 `[projects."<path>"]` 下必须有 `trust_level = "trusted"`。icydog 绝不自动授信。对于受信任的项目，icydog 将 skill 链接放在项目内的 `.agents/skills/`，将 MCP 条目写入 `.codex/config.toml`。

项目节点的 `projectClients` 列出可用客户端。没有可用客户端时，项目保留绑定并显示 `pending`。用 Claude Code 或 Kimi Code 打开该目录，或在 Codex 中信任该项目后，点击「应用」。如果某个客户端的项目记录无法读取或解析，icydog 会保留该客户端已有的托管链接和 MCP 条目。

全局 Agent 自动探测。各客户端的完整路径与格式见 [docs/development.md](docs/development.md)。

## 安装

[下载 Windows 或 macOS 版 icydog](https://icydog.wylong.uno/#download)。v0.1.1 是更名后首次重新编译的版本，使用独立的 `~/.icydog` 数据目录，不会自动迁移旧版配置。

| 平台 | 架构 | 安装包 |
| --- | --- | --- |
| Windows | x64 | [`icydog_0.1.10_x64-setup.exe`](https://icydog-downloads.wylong.uno/download/v0.1.10/icydog_0.1.10_x64-setup.exe) |
| macOS | Universal（Apple Silicon + Intel） | [`icydog_0.1.10_universal.dmg`](https://icydog-downloads.wylong.uno/download/v0.1.10/icydog_0.1.10_universal.dmg) |

SHA-256 校验和：[`SHA256SUMS.txt`](https://icydog-downloads.wylong.uno/download/v0.1.10/SHA256SUMS.txt)。

旧版用户需先手动安装 v0.1.8。此后，桌面端会在启动时检查正式版，也可在「设置 → 常规」手动检查。保存工作并退出已连接的 Agent 后，点击「安装并重启」。应用会验证更新包及其签名中的版本号。

> Windows 安装包尚无 Authenticode 签名，macOS 版尚无 Developer ID 签名和公证。手动下载后请先核对 SHA-256 校验和。

Windows 需要 [WebView2](https://developer.microsoft.com/microsoft-edge/webview2/)（Windows 11 与较新的 Windows 10 已自带）。

### 从源码构建

前置：Rust stable（Windows 用 MSVC，macOS 用 Xcode Command Line Tools）、Node.js 20+、pnpm 10+。

```bash
# 桌面端开发
cd apps/desktop
pnpm install
pnpm tauri dev

# 构建生产安装包
pnpm tauri build
```

提交前请运行测试与类型检查：

```bash
cargo test --workspace
cd apps/desktop && pnpm build
```

## 快速开始

桌面端根据当前系统显示窗口控件、快捷键和路径示例。下文用 `~` 表示用户主目录。

| 系统 | 默认配置中心 | 文件管理器 | 命令行 |
| --- | --- | --- | --- |
| Windows | `%USERPROFILE%\.icydog` | 文件资源管理器 | PowerShell |
| macOS | `~/.icydog` | 访达 | 终端 |

1. **绑定 Agent**。打开「整理指南」，在目标全局 Agent 旁点击「绑定」。首次绑定或升级后，完全退出并重新打开该客户端。
2. **复制整理指令**，粘贴到已绑定的 Agent 对话中并发送。「请调用 icydog 的 `refresh` 工具，整理本机所有已检测到的全局 Agent 的 Skill 和 MCP，并列出新增项和冲突。」画布会自动更新。「应用」只同步现有绑定。
3. **添加包**：右键画布可导入本地目录、GitHub 仓库或启动命令；内容统一存到 `~/.icydog/store/`。
4. **连接配置**。导入 MCP 后会自动创建同名配置。Skill 包需要先创建配置。从配置节点拖线到全局 Agent 或项目即可绑定。

Windows 上重复启动同一配置中心会唤起已有窗口。尚未导入包时，可在引导页选择 Agent 查看插件。新增节点会避开已有节点，尽量保留你手动调整的位置。

未绑定或已停用全部配置的 Agent 属于正常状态。更新 MCP 前会检查已绑定的目标。若项目暂时不可访问或检测到手动修改的同名条目，请先恢复目录或处理冲突，再点「更新包」。包目录已被其他名称占用时，请换一个名称导入。

Codex 会检查 `~/.agents/skills/` 和 `$CODEX_HOME/skills/`（默认 `~/.codex/skills/`）。共享 Skill 在原目录建链。内置项、隐藏目录、链接和两个目录中的同名冲突都会跳过。

在 Windows 安装完成页勾选启动选项后点击「完成」即可打开 icydog。导入、更新与整理调用的辅助命令在后台运行。「更新包」会拉取最新内容并同步绑定的 Agent，仅适用于仓库和可访问的独立本地源目录。「诊断」只检查，不写入客户端配置。点击「重新应用并复查」才会同步启用的配置并显示剩余问题。

整理会修复重叠或反向连接的布局，也可点击「重新排列节点」恢复三列。停用 MCP 配置会保留绑定并移除客户端文件中的托管条目。若已打开的客户端仍显示旧工具，请重新连接 MCP 或重启客户端。整理会跳过 Codex 桌面端内置的 `node_repl`，旧版误接管且来源和内容均可核实的独占条目将交还 Codex。

## 卸载 icydog

请先退出所有 Agent。v0.1.3 在设置中新增「卸载前清理」。如果自定义了 `ICYDOG_HOME` 或客户端目录，请在相同环境中执行清理。

- **Windows** — 在系统「设置 → 应用 → 已安装的应用」中卸载 icydog。卸载程序会在确认后先清理配置，再移除应用。就地更新或重装会跳过清理。
- **macOS** — 在 icydog 中打开「设置 → 卸载前清理 → 查看卸载前清理选项」，选择「清理并退出」。等应用退出后，在访达的「应用程序」中将 `icydog.app` 移到废纸篓。直接拖到废纸篓会跳过清理。

清理会将Agent 整理时接管的 Skill 和 MCP 条目恢复到原来的全局客户端，清空绑定，并移除全局和项目中的托管 Skill 链接、MCP 条目（包括 icydog 自身注册）及带标记的 Git 排除规则。

从 v0.1.3 起，清理时会将通过 icydog 启停过的原生插件恢复到首次切换前的状态。已移除或已恢复原状态的插件会跳过，清理不会删除插件。

清理 DeepSeek Harness 时，icydog 会逐个核对各份配置文件。若同名服务的设置不同，或某份文件缺少该条目，整理时会保留原配置，不接管该服务。

**卸载后如需继续使用通过 icydog 新增的 Skill 和 MCP，请在各客户端自行配置。**

清理后，配置中心的 `uninstalled-<时间戳>/` 备份不会自动加载。如需重新使用，请打开「整理指南」重新绑定 Agent 并配置。

旧版可能缺少接管记录，只能恢复可核实来源的内容。如遇同名冲突或写入失败，请先解决问题并重试清理，再移除应用。

从 `icedog` 升级时，icydog 会检查遗留的 `icedog` 和 `icydog-icedog` 自注册条目。只有与旧版注册内容匹配且可执行文件已不存在的条目才会被清理。同名的自定义条目会保留。

## 工作原理

```mermaid
flowchart LR
  subgraph Store[中央 store]
    P[包快照]
  end
  subgraph Routing[原子路由]
    C[配置]
  end
  P -->|select| C
  C -->|apply| A[全局 Agent]
  C -->|apply| J[项目 Agent]
```

- **状态**：`~/.icydog/state.toml` 保存包、配置、Agent 与绑定关系；`~/.icydog/ui-layout.json` 只保存画布位置。
- **内容**：`~/.icydog/store/<package>/` 每个包只保存一份快照。skill 以链接写入目标；MCP 渲染成各客户端原生格式。
- **托管边界**：skill 链接必须指向 store；MCP 中 `icydog-` 前缀的 key（以及保留的 `icydog` 自身条目）归 icydog 管理，其余用户内容原样保留。
- 在 **设置 → 常规 → 配置中心** 查看构建类型、实际路径和目录来源。正式版默认使用 `~/.icydog`，开发版默认使用 `~/.icydog-dev`。可用 `ICYDOG_HOME` 覆盖状态目录。开发版将全局写入隔离到状态目录，除非设置了 `ICYDOG_ALLOW_REAL_TARGETS=1`。项目写入仍指向所选目录。
- **冲突与错误**：已有同名非托管 skill 或 MCP 条目会报 `conflict` 且永不覆盖。apply 出错时 state 已保存不回滚，错误会显示在界面与 `apply_errors` 中，并记录到 `~/.icydog/logs/`。

## CLI 与 MCP

桌面端和 CLI 共用同一套核心逻辑与状态目录：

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

`icydog mcp` 可启动 stdio 服务。仅已绑定、已启用且客户端条目匹配的全局 Agent 能调用 `refresh`。CLI 不再提供直接整理命令。

## 文档

- [官网](https://icydog.wylong.uno)
- [开发文档](docs/development.md)：架构、磁盘布局、写入规则、客户端适配器以及完整 CLI / MCP 参考
- [AGENTS.md](AGENTS.md)：贡献者与 Coding Agent 的约定
- [发布包](https://icydog.wylong.uno/#download)：Windows 与 macOS 预构建安装包

## 参与贡献

请从工作分支向 `dev` 提交 PR。仅本仓库的 `dev` 可以向 `main` 提交发版 PR。提交前请阅读[贡献与 CI 指南](CONTRIBUTING.md)。

欢迎提交 Issue 和 Pull Request。业务逻辑请统一放在 `crates/core`，保证 CLI、桌面端和 MCP 服务行为一致；行为改动请在 `crates/core/tests/flow.rs` 补集成测试，并在提交前运行 `cargo test --workspace` 与 `pnpm build`。

## 许可证

icydog 采用 [Apache License 2.0](LICENSE) 开源许可证。

<div align="center">
  <sub>Built with Rust, Tauri, and Vue. <a href="https://icydog.wylong.uno">icydog.wylong.uno</a></sub>
</div>
