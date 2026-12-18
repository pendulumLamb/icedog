# icedog

本地 coding agent 的 skill / MCP 集中管理控制台：包安装一次，按 **包 → 原子配置 → Agent** 三层关系路由到各全局位置与项目。桌面端用节点连线图展示和操作关系，CLI 与桌面端共享同一套 Rust 核心逻辑。

- 开发文档：[docs/development.md](docs/development.md)

## 当前能力

- 导入本地目录或 git/GitHub 仓库中的 skill（`SKILL.md`）与 MCP（`mcp.toml`）包；也可以直接粘贴启动命令（`npx -y tavily-mcp`），仓库缺少 `mcp.toml` 时会从 `package.json` / README 里推断启动命令；目录下有多个 skill 子目录时会合成一个多 skill 包（如 `apifox-*` → `apifox`）；远程来源默认安装最新 tag，重复导入同名包会更新现有快照
- 原子配置：一个配置只对应一个包，可启用/停用，可绑定多个 Agent；skill 包可在配置内逐个开关具体 skill（新建配置只需填写配置名）
- 写入 Kimi Code / Claude Code：包内每个 skill 分别通过目录链接写入（Windows junction / Unix symlink），MCP 合并托管条目并保留原配置
- 桌面端：右键画布添加包；节点尾巴拉线松开弹出操作菜单；点击节点/连线打开右侧抽屉；抽屉底部带删除确认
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
