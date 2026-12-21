# icedog 开发文档

## 1. 项目目标

为本地 coding agent 提供一个集中式的 skill / MCP 管理控制台：

- 包统一安装到中央目录，不重复散落在各个项目与 Agent 配置中。
- 通过包、配置、Agent 三层关系把包路由到实际使用方。
- 桌面端用节点连线图展示关系，CLI 与桌面端共享同一套状态与逻辑。
- 默认只安装最新版本，不保留多版本共存与版本管理界面。

## 2. 核心模型

```
包 (Package) ──► 原子配置 (Config) ──► Agent (Agent)
```

| 层 | 含义 | 关键字段 |
|---|---|---|
| 包 | 逻辑身份：一个 skill、一个多 skill 集合或一个 MCP；保存唯一一份最新快照 | 名称、类型（`skill` / `mcp`）、来源、digest、commit、skill 列表 |
| 配置 | 原子配置：只对应一个包，可整体启用/停用，并可逐项选择启用包内的哪些 skill | `package`、`enabled`、`disabled_skills` |
| Agent | 实际消费者：某客户端的全局位置，或某项目内的某客户端 | 客户端、作用域（global / project）、目标路径、配置列表 |

约束：

1. **每个包只安装一份内容**（最新快照），不存在版本节点与多版本切换；重复导入同名包会拉取最新内容并替换现有快照。
2. **配置原子化**：一个配置只对应一个包，不混合多个包，也不能把 MCP 与 skill 放进同一配置。
3. **一个 Agent 可以绑定多个原子配置，但每个包最多出现一次**；没有继承、优先级、覆盖、deny。
4. **配置只保存包与启用状态**，不保存 MCP 环境变量、密钥、项目专属设置；这些内容留在各 Agent 原生配置里。
5. **配置可以启用或停用**。停用后保留配置与 Agent 绑定关系，但停止向各 Agent 写入该项功能，并清理已写入的托管链接/条目；重新启用后自动恢复写入。skill 包还可以在配置内逐个开关具体 skill，关闭的 skill 不写入 Agent，已有链接会被清理；新导入或新增的 skill 默认启用。
6. **被引用的对象不可删除**：被配置引用的包不可删，被 Agent 引用的配置不可删。
7. **删除 Agent** 会清理该 Agent 中由 icedog 写入的托管内容并移除节点；全局 Agent 删除后写入 `ignored_agents`，不再自动探测显示。
8. 图上的边只有两种，全部由状态推导：
   - `select`：包 → 配置
   - `apply`：配置 → Agent

节点坐标、缩放等只属于 UI 布局，不是事实来源。

## 3. 磁盘布局

所有状态集中在用户目录下。目录解析规则由 `icedog_core::state_dir` 统一提供：

- 优先使用非空环境变量 `ICEDOG_HOME`；
- release 构建默认 `~/.icedog`；
- debug 构建默认 `~/.icedog-dev`，避免开发调试污染真实的 Agent 配置与 skill 链接；
- debug 构建下各客户端的全局配置目录默认映射到 `<state_dir>/targets` 沙箱中；只有显式设置 `ICEDOG_ALLOW_REAL_TARGETS=1` 才允许指向真实全局配置。

```
~/.icedog/ 或 ~/.icedog-dev/ 或 $ICEDOG_HOME
  store/<package>/              # 包内容快照（每个包唯一一份）
  state.toml                    # 包、配置、Agent 的声明
  ui-layout.json                # 节点坐标与视口，可删除重建
  .lock                         # 写操作文件锁
  cache/                        # 可丢弃缓存（扫码仓库缓存、临时目录）
  targets/                      # debug 模式全局 Agent 沙箱根目录
```

### 3.1 包内容约定

包来源可以是本地目录、git 仓库或 GitHub 仓库；git / GitHub 来源记录仓库与包在仓库中的子路径（支持 monorepo，例如 `anthropics/skills` 下的 `skills/frontend-design`）。

- 导入时把内容复制到 `store/<package>/`，之后不依赖原路径。
- 远程来源默认安装**最新版本**：从仓库 tags 中选创建时间最新的非 prerelease tag；若仓库没有 tag，则使用默认分支 HEAD。
- **skill 包**：
  - 单 skill：根目录直接包含 `SKILL.md`，整个目录作为一个包导入，不再扫描同级 skill 的 Markdown 引用关系。
  - 多 skill 集合：所选目录根下没有 `SKILL.md`/`mcp.toml`，但有多个带 `SKILL.md` 的直接子目录，则整体作为一个包导入；未显式指定包名时默认取共同前缀（如 `apifox-*` → `apifox`）。
  - 插件 / 嵌套仓库：根目录没有 `SKILL.md`/`mcp.toml` 且直接子目录也不是 skill 时，会读取 `.claude-plugin/plugin.json`、`.kimi-plugin/plugin.json`、`.codex-plugin/plugin.json` 里的 `skills` 路径，或依次尝试 `.claude/skills`、`.agents/skills`、`skills`，把其中的 skill 集合整体收进一个多 skill 包；未显式指定包名时优先使用插件清单的 `name`，否则取仓库/目录名。
  - 多 skill 包快照布局为 `store/<package>/<skill-name>/...`。
- **MCP 包**：目录内包含 `mcp.toml`（含 `command` 或 `url`）；`name`、`description` 不写入 Agent 配置，其余字段转换为 MCP server 条目。
- **直接粘贴启动命令**：来源字段也可以是一条启动命令（`npx`、`uvx`、`docker`、`node`、`python` 等作为首个 token）。命令里带仓库地址（URL 或 `owner/repo`）时按该仓库导入；否则用命令本身生成 MCP 包，`mcp.toml` 写入 `command` 与其余 token 作为 `args`，包名取命令里第一个非选项参数（如 `npx -y tavily-mcp@latest` → `tavily-mcp`）。
- **仓库缺少 `mcp.toml`**：导入 MCP 源码仓库时先看根目录 `package.json`（有 `bin` 或依赖含 `modelcontextprotocol` 时用 `npx -y <name>`），再在根目录 README 里找 `mcpServers` 配置片段（`command`/`args`/`env` 或 `url`），据此生成 `mcp.toml`。
- 同时存在 `SKILL.md` 与 `mcp.toml`，或都不满足以上任一条件时，导入失败。
- 重新导入同名包：类型必须一致，先生成新快照再原子替换 store 目录与 state 中的 digest/commit，并自动 apply 到已绑定的 Agent。
- 旧版 `state.toml`（带 `versions` 字段的四层模型）加载时会自动迁移：选择其中一个版本目录提升为 `store/<package>/`，去掉配置里的 `version` 字段并写入 `schema_version = 2`。

### 3.2 `state.toml`

```toml
schema_version = 2

[packages.ponytail]
kind = "skill"
commit = "abc1234"
digest = "sha256:..."

[packages.ponytail.source]
type = "github"
repo = "anthropics/skills"
path = "skills/frontend-design"

[packages."github-mcp"]
kind = "mcp"
digest = "sha256:..."

[packages."github-mcp".source]
type = "local"
path = "D:\\src\\github-mcp"

[configs.ponytail-default]
package = "ponytail"
enabled = true
# disabled_skills = ["apifox-branch"]

[configs."github-default"]
package = "github-mcp"
enabled = true

[agents."kimi-code:global"]
client = "kimi-code"
scope = "global"
configs = ["ponytail-default", "github-default"]

[agents."claude-code:project:D:/work/a"]
client = "claude-code"
scope = "project"
target = "D:/work/a"
configs = ["ponytail-default"]
```

字段说明：

- `packages.<name>`：`kind`、`source`、`digest`（内容摘要）、可选 `commit`。
- `configs.<name>`：`package`（必须是已存在的包）、`enabled`（默认 `true`）与可选 `disabled_skills`（该配置停用的 skill 名列表，默认空即全部启用）。`enabled` 为 `false` 时保留配置与绑定，但不写入 Agent 并清理已写入的托管产物；`disabled_skills` 中的 skill 同样不写入并被清理。
- `agents.<id>`：`client`、`scope`、项目作用域的 `target`、`configs` 列表（同一包不可重复）。
- `ignored_agents`（可选）：不再自动探测显示的全局 Agent id 列表。

### 3.3 `ui-layout.json`

```json
{
  "nodes": {
    "pkg:ponytail": { "x": 0, "y": 120 },
    "cfg:ponytail-default": { "x": 280, "y": 120 }
  },
  "viewport": { "x": 0, "y": 0, "zoom": 1 }
}
```

节点 ID 使用稳定格式：`pkg:<package>`、`cfg:<config>`、`agent:<agent-id>`。布局文件缺失或损坏时用 dagre 重新计算。

## 4. 写入各 Agent 的规则

| 包类型 | 写入方式 |
|---|---|
| skill | 包内每个 skill 分别在目标 skill 目录下创建目录链接：单 skill 包指向 `store/<package>/`，多 skill 包指向 `store/<package>/<skill-name>/`（链接名为子目录名）；Windows 用 NTFS junction，Unix 用 symlink |
| MCP | 在目标 MCP 配置文件里写入托管 server 条目，key 为 `icedog-<package>` |

规则：

- 对每个 Agent，期望状态由它绑定的原子配置推导：skill 配置对应包内每个未停用 skill 的链接（单 skill 一个，多 skill 多个），MCP 配置对应一条托管配置项；多个原子配置互不影响。停用的配置与配置内停用的 skill 不进入期望状态，已有托管产物会被清理，绑定关系保留。
- **保留未托管内容**：Agent 配置文件中已有条目、环境变量等原样保留；只增删改 icedog 自己管理的条目。
- 目标位置已存在同名的非托管 skill 或 MCP 条目时，不覆盖，记为 `conflict`。
- 项目内生成的 skill 链接路径写入项目的 `.git/info/exclude`（若是 git 仓库），链接被清理时同步移除对应条目。
- 写操作幂等：重复 `apply` 不产生变化；删除绑定或停用配置后，`apply` 清理遗留的托管链接和条目。
- 适配器解析全局客户端目录时必须经过 `icedog_core::target_sandbox_dir()`；返回 `Some(root)` 时把所有全局目标映射到该沙箱根目录下。

客户端路径：

| 客户端 | 全局 skill / MCP | 项目 skill / MCP |
|---|---|---|
| `kimi-code` | `~/.kimi-code/skills/`、`~/.kimi-code/mcp.json` | `.kimi-code/skills/`、`.kimi-code/mcp.json` |
| `claude-code` | `~/.claude/skills/`、`~/.claude.json` | `.claude/skills/`、`.mcp.json` |

## 5. 架构

### 5.1 仓库结构

```
Cargo.toml                    # Rust workspace
crates/
  core/                       # 业务核心
  cli/                        # icedog 命令行
apps/
  desktop/
    src-tauri/                # Tauri v2 应用，命令层薄封装
    src/                      # Vue 3 前端
docs/development.md
```

### 5.2 core 模块

- `model`：包、配置、Agent、图快照等类型。
- `state`：`state.toml` 读写、旧版迁移、文件锁（std `File::lock`）+ 原子写。
- `store`：包导入、digest 计算、快照写入/替换、git 仓库最新 tag 解析。
- `ops`：所有写操作与引用/冲突校验。
- `adapters`：Kimi Code / Claude Code 路径解析、链接、MCP 配置合并、状态检查。
- `graph`（在 ops 中）：由 state 与适配器检查结果生成完整图快照。

### 5.3 CLI

```text
icedog add <path-or-git-url> [--name <name>] [--path <subpath>]
icedog package list
icedog package delete <package>
icedog config create <name> <package>
icedog config enable <name>
icedog config disable <name>
icedog config rename <name> <new-name>
icedog config skill <name> <skill> [--disable]
icedog config delete <name>
icedog agent list
icedog agent add <client> --project <path>
icedog agent bind <agent-id> <config>
icedog agent unbind <agent-id> <config>
icedog agent delete <agent-id>
icedog apply [--agent <agent-id>]
icedog status [--json]
icedog doctor [--fix] [--json]
icedog ui
```

### 5.4 Tauri 桌面端

- 前端只通过 `invoke` 调用命令，不直接读写文件；目录选择用 `dialog` 插件，打开目录由 Rust 端 `opener` 插件完成。前端能力只授予 `dialog:allow-open` 与窗口控制权限（`core:default` 已含事件监听），不授予未在前端使用的 `opener:*` 权限。
- 涉及文件系统、锁等待或 git 的命令统一使用 `async` + `spawn_blocking`，避免阻塞主线程/WebView。
- 生产与开发 CSP 在 `tauri.conf.json` 的 `app.security` 中配置：仅允许自身脚本/样式（`style-src` 含 `unsafe-inline` 以支持 Vue Flow 与动态样式）、本地字体、`data:` 光标图片，以及 Tauri IPC（`ipc: http://ipc.localhost`）与 Vite HMR 连接。
- 命令：`get_graph`、`get_state_dir`、`open_state_dir`、`open_store_dir`、`import_package`、`check_package_update`、`create_config`、`rename_config`、`set_config_enabled`、`set_config_skill_enabled`、`delete_config`、`delete_package`、`delete_agent`、`bind_agent_config`、`unbind_agent_config`、`add_project_agent`、`apply_all`、`doctor`、`load_layout`、`save_layout`。
- 每个写命令在持有状态文件锁期间完成保存与 apply，再返回最新图快照，前端直接替换 store；避免并发进程交叉覆盖。

## 6. 前端

### 6.1 技术栈

- Vue 3 `<script setup>` + TypeScript（6.x，受 vue-tsc peer 约束）+ Vite + pnpm
- `@xyflow/vue`（Vue Flow v2，含 Background / Controls / MiniMap）
- `@dagrejs/dagre`：左到右分层自动布局
- Pinia：UI 状态与图快照
- Tailwind CSS v4 + shadcn-vue（Reka UI 基座）
- `@lucide/vue`：图标；`@fontsource-variable/geist` 本地字体
- 主题 preset：Luma、Neutral、Emerald chart、Geist、Lucide、Medium 圆角

### 6.2 页面结构与交互

- 顶部工具栏右侧只保留 **刷新、体检、应用** 三个按钮。
- 中间画布：首次进入且没有任何包时画布为空，用同色系浅一层底色和提示文字说明“右键添加包”，节点列表为空。
- 右键画布弹出菜单，选项为「添加包」；点击后打开导入对话框，可输入地址、选择本地文件夹，可选包名；目录下有多个 skill 子目录时会合并成一个多 skill 包。
- 每个节点右侧都有尾巴（source handle）；从尾巴拉线松开会在鼠标位置弹出操作选项：
  - 包：新建配置、查看详情
  - 配置：启用/停用、绑定到 Agent、添加项目 Agent、打开配置面板、删除未引用配置
  - Agent：绑定配置、添加项目 Agent、查看详情
  - 拖到目标节点上松开时，菜单顶部优先给出“配置 → Agent 绑定”等直达操作。
- 点击节点或连线打开右侧 Sheet 抽屉：展示详情、状态、绑定列表、启停开关等；配置抽屉中按包内 skill 列出名称与描述，每个 skill 一个开关决定是否启用；配置名旁的铅笔按钮可重命名配置（同步更新已绑定 Agent 的引用）；每个节点抽屉底部有删除按钮，点击后先弹出确认对话框再执行；连线抽屉中 apply 连线可解除绑定。
- 弹窗：添加包、新建配置（从包的节点菜单进入，只需填写配置名）、添加项目 Agent、删除确认。

### 6.3 节点与边

节点：`PackageNode`、`ConfigNode`、`AgentNode`（不再有版本节点）。节点和边的样式使用 shadcn 语义变量：`bg-card border-border`、选中 `ring-ring`、成功状态 Emerald、冲突/漂移 `destructive`。

边：

- `select`：包 → 配置，表示配置使用该包。
- `apply`：配置 → Agent，表示配置应用到 Agent。

### 6.4 数据流

1. 启动调用 `get_graph`。
2. 后端返回图快照，Pinia 保存；节点坐标优先取 `ui-layout.json`，缺失时由 dagre 计算；没有任何包时不渲染节点。
3. 右键菜单、尾巴拉线菜单和抽屉操作调用 Tauri 写命令；成功后用返回快照更新界面，失败时 toast 提示。
4. 用户拖动节点后保存 `ui-layout.json`。

## 7. 开发环境与命令

前置依赖：Rust stable（MSVC 工具链）、Node.js 最新稳定版、pnpm 最新稳定版、Tauri v2 所需的 Windows WebView2 与构建工具。所有工具链与依赖采用搭建时的最新稳定版；提交 `pnpm-lock.yaml` 与 `Cargo.lock`。

```bash
# Rust 核心与 CLI
cargo test --workspace
cargo run -p icedog-cli -- --help

# 桌面端
cd apps/desktop
pnpm install
pnpm tauri dev
pnpm build
```

开发模式使用 `~/.icedog-dev` 和 `<state_dir>/targets` 沙箱；CSP 已配置，发布前补齐正式图标与版本号。

## 8. 测试

- core 单元测试：目录/沙箱解析、junction 往返、非托管目录识别。
- 集成测试（临时目录）：本地 skill/MCP 完整流程（导入、建配置、项目 Agent、绑定、写入、停用清理、重新启用、冲突、引用保护）、按相对引用自动合并多 skill 包并多链接写入、同名包重导更新、删除 Agent 清理并隐藏全局 Agent、旧版四层 state 迁移。
- 前端：`pnpm build`（vue-tsc + vite build）验证类型与打包。

## 9. 已知限制 / 后续

- 尚无文件 watcher 自动刷新（靠刷新按钮或命令完成后刷新）。
- 没有版本历史/回滚界面；重复导入同名包会更新到仓库最新 tag（或默认分支 HEAD）。
- 删除全局 Agent 后暂无界面入口恢复自动探测（会写入 `ignored_agents`）。
- 链接创建失败时的复制模式回退、安装包发布脚本、更多客户端适配器（Codex、Cursor 等）尚未实现。
