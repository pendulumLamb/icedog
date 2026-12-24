# icedog

本地 coding agent 的 skill / MCP 集中管理控制台：包安装一次，按 **包 → 原子配置 → Agent** 三层关系路由到各全局位置与项目。桌面端用节点连线图展示和操作关系，CLI 与桌面端共享同一套 Rust 核心逻辑。

- 开发文档：[docs/development.md](docs/development.md)

## 当前能力

- 导入本地目录或 git/GitHub 仓库中的 skill（`SKILL.md`）与 MCP（`mcp.toml`）包；也可以直接粘贴启动命令（`npx -y tavily-mcp`），仓库缺少 `mcp.toml` 时会从 `package.json` / README 里推断启动命令；目录下有多个 skill 子目录时会合成一个多 skill 包（如 `apifox-*` → `apifox`）；远程来源默认安装最新 tag，重复导入同名包会更新现有快照
- 原子配置：一个配置只对应一个包，可启用/停用，可绑定多个 Agent；skill 包可在配置内逐个开关具体 skill（新建配置只需填写配置名）；导入 MCP 包会自动创建 `<package>-default` 配置，可直接绑定
- 支持 13 种主流 Agent（Claude Code、Kimi Code、Codex、Gemini CLI、Grok Build、OpenCode、Hermes Agent、Pi、MiniMax Code、DeepSeek Harness、Antigravity、Oh My Pi、ZCode）：包内每个 skill 分别通过目录链接写入各客户端全局 `skills/`，MCP 按各客户端原生格式（JSON / JSONC / TOML / YAML / DSH profile）合并托管条目并保留其余内容（`icedog-` 前缀的 key 归 icedog 管理，未托管条目、注释原样保留）；项目 Agent 写入支持项目级配置的 Claude Code 与 Kimi Code；写入失败时操作仍保存状态并弹出警告、Agent 标为冲突；已删除的项目目录不会被 apply 重建
- 接管已有配置：点击刷新会重新检测本机全局 Agent，并把全局 skill 目录里已有的 skill 与全局 MCP 配置里的已有条目导入为包 / 配置并绑定到对应 Agent；导入时按 `~/.agents/.skill-lock.json`、GitHub 仓库内容（搜索并匹配 `SKILL.md` 路径）或名称前缀归类成包，MCP 通过 npm / PyPI 元数据反查原仓库写入来源，不同客户端里同名同内容的 MCP 共用一个包和配置（重复刷新幂等；离线时退回前缀分组）
- Agent 接入：`icedog mcp` 或桌面端 `icedog-desktop mcp` 提供 stdio MCP 服务（查看状态、刷新接管、导入包、建配置、绑定、应用、体检等工具）；桌面端启动时会自动把自身 MCP 作为保留包 `icedog` 加入 store、生成 `icedog-default` 配置并绑定到已检测到的全局 Agent（按各客户端原生格式写入 `icedog` 条目，随配置启停/解绑自动清理，已有不同命令的手工 `icedog` 条目视为冲突不覆盖），设置面板可查看注册状态并手动重新注册；桌面端监听 `state.toml` 变化，外部改动后画布自动刷新
- 运行日志：使用 `tracing` 将刷新、导入、绑定、应用、体检等操作记录到 `<state_dir>/logs/icedog.log.<日期>`（按天滚动）；导航栏的日志按钮可随时查看最近记录
- 桌面端：右键画布添加包；节点尾巴拉线松开弹出操作菜单；点击节点/连线打开右侧抽屉；Agent 抽屉在绑定配置下方展示该 Agent 已安装的插件，可直接停用/启用，效果等同于在 Agent 内手动操作其自身插件配置（支持 Claude Code、Kimi Code、OpenCode、Gemini CLI、Pi、Hermes Agent、Oh My Pi、ZCode 全局，其余显示暂不支持）；抽屉底部带删除确认
- 开发/生产隔离：release 使用 `~/.icedog`，debug 使用 `~/.icedog-dev` 且默认将全局 Agent 目标映射到沙箱

## 开发

前置：Rust stable（MSVC）、Node.js、pnpm、WebView2。

```bash
# 桌面端开发
cd apps/desktop
pnpm install
pnpm tauri dev

# CLI
cargo run -p icedog-cli -- --help

# 测试
cargo test --workspace
cd apps/desktop && pnpm build
```

调试 CLI 时建议用 `ICEDOG_HOME` 指向临时目录，避免读写本机真实 Agent 配置：

```bash
ICEDOG_HOME=/tmp/icedog-dev cargo run -p icedog-cli -- status
```
