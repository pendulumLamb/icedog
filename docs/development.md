# icydog 开发文档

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
| Agent | 实际消费者：某客户端的全局位置，或某个项目（项目内支持项目级配置的客户端） | 客户端（项目 Agent 为 `*`）、作用域（global / project）、目标路径、配置列表 |

约束：

1. **每个包只安装一份内容**（最新快照），不存在版本节点与多版本切换；重复导入同名包会拉取最新内容并替换现有快照。
2. **配置原子化**：一个配置只对应一个包，不混合多个包，也不能把 MCP 与 skill 放进同一配置。MCP 包只有一个配置，配置名与包名（即 MCP 名）相同，不可新建第二个或重命名；skill 包可建多个配置。
3. **一个 Agent 可以绑定多个原子配置，但每个包最多出现一次**；没有继承、优先级、覆盖、deny。
4. **配置只保存包与启用状态**，不保存 MCP 环境变量、密钥、项目专属设置；这些内容留在各 Agent 原生配置里。
5. **配置可以启用或停用**。停用后保留配置与 Agent 绑定关系，但停止向各 Agent 写入该项功能，并清理已写入的托管链接/条目；重新启用后自动恢复写入。skill 包还可以在配置内逐个开关具体 skill，关闭的 skill 不写入 Agent，已有链接会被清理；新导入或新增的 skill 默认启用。
6. **被引用的对象不可删除**：被配置引用的包不可删，被 Agent 引用的配置不可删。
7. **删除 Agent** 会清理该 Agent 中由 icydog 写入的托管内容并移除节点；全局 Agent 删除后写入 `ignored_agents`，不再自动探测显示（已绑定的 Agent 执行整理可恢复）。
8. 图上的边只有两种，全部由状态推导：
   - `select`：包 → 配置
   - `apply`：配置 → Agent

节点坐标、缩放等只属于 UI 布局，不是事实来源。

## 3. 磁盘布局

桌面端「设置 → 常规 → 配置中心」显示当前使用的目录、构建类型和目录来源。Tauri 的 `get_state_info` 通过 `icydog_core::state_info` 返回 `path`、`debug` 和 `overridden`，与 `state_dir` 使用同一套解析规则。构建类型取自编译标志，不能从文件夹名推断。

桌面端在挂载前通过 `desktop_platform` 获取目标平台。Windows 使用右侧窗口按钮，macOS 通过 `src-tauri/tauri.macos.conf.json` 叠加原生标题栏并给左侧系统按钮预留空间。修改窗口尺寸或最小尺寸时，同步检查两份配置中的主窗口。官网演示通过模拟 IPC 提供平台并绘制窗口按钮。程序只按平台调整内置示例与操作文案，保留后端返回的实际目录、用户输入和 URL。

- 优先使用非空环境变量 `ICYDOG_HOME`；
- 从 v0.1.8 起，桌面端在发布构建启动后异步查询 `https://icydog-downloads.wylong.uno/latest.json`。用户在「设置 → 常规」可检查更新，确认后才下载、验签并安装。调试构建和网页演示不检查更新。更新与卸载清理互斥。版本、签名及发布流程见 [CI/CD](ci-cd.md)。
- release 构建默认 `~/.icydog`；
- debug 构建默认 `~/.icydog-dev`，避免开发调试污染真实的 Agent 配置与 skill 链接；
- debug 构建下各客户端的全局配置目录默认映射到 `<state_dir>/targets` 沙箱中；只有显式设置 `ICYDOG_ALLOW_REAL_TARGETS=1` 才允许指向真实全局配置。

```
~/.icydog/ 或 ~/.icydog-dev/ 或 $ICYDOG_HOME
  store/<package>/              # 包内容快照（每个包唯一一份）
  original-skills/<client>/<skill>/  # 接管时保留的 Skill 原目录
  uninstalled-<timestamp>/          # 卸载清理成功后的本地备份，不自动加载
  state.toml                    # 包、配置、Agent 声明及接管与清理记录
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
- MCP 包导入（含同名更新）后若还没有任何配置引用它，会自动创建一个与包同名的配置（MCP 包只允许这一条配置），可直接绑定；skill 包仍需手动新建配置。
- 旧版 `state.toml` 加载时会自动迁移并写回当前 `schema_version = 5`。带 `versions` 字段的四层模型会选择一个版本目录提升为 `store/<package>/` 并去掉配置里的 `version` 字段；v2 中按客户端区分的项目 Agent（`<client>:project:<target>`）会合并为单个项目 Agent（`*:project:<target>`），绑定配置去重合并（同一包绑定了不同配置时保留两者并在图中显示冲突，需手动解绑其一）；v3 中 MCP 包的多个或 `<package>-default` 配置会合并重命名为与包同名的单一配置，Agent 绑定同步合并去重。迁移到 v5 时，既有包名会记入 `legacy_packages`，用于判断缺少接管记录时可以恢复哪些内容。

### 3.2 `state.toml`

```toml
schema_version = 5
uninstall_prepared = false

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

[agents."*:project:D:/work/a"]
client = "*"
scope = "project"
target = "D:/work/a"
configs = ["ponytail-default"]
```

字段说明：

- `packages.<name>`：`kind`、`source`、`digest`（内容摘要）、可选 `commit`。
- `configs.<name>`：`package`（必须是已存在的包）、`enabled`（默认 `true`）与可选 `disabled_skills`（该配置停用的 skill 名列表，默认空即全部启用）。`enabled` 为 `false` 时保留配置与绑定，但不写入 Agent 并清理已写入的托管产物；`disabled_skills` 中的 skill 同样不写入并被清理。
- `agents.<id>` 保存 `client`、`scope`、项目作用域的 `target` 和 `configs` 列表（同一包不可重复）。项目 Agent 的 id 为 `*:project:<target>`、`client = "*"`。同一目录共用一个节点，Claude Code、Kimi Code 和 Codex 各自判断是否可用。图快照的 `projectClients` 从客户端记录推导，不写入 `state.toml`。全局 Agent 仍按客户端区分（`claude-code:global`、`kimi-code:global`、`codex:global` 等）。
- `ignored_agents`（可选）：不再自动探测显示的全局 Agent id 列表。
- `adopted_skills` 按客户端与 Skill 名记录接管的包名。`adopted_mcps` 按客户端与原始键名保存接管前的条目值，以 JSON 字符串记录原生选项。条目可能含密钥或环境变量，勿将状态文件及备份提交到仓库或打印到日志。
- DeepSeek Harness 的接管记录按 `deepseek-harness:<profile>` 分开保存。只有所有写入目标中的原始条目一致且能无损重建，才接管该服务。分发先检查全部目标的冲突。清理旧版注册与卸载均独立检查每个 profile 的原生值。
- `original_plugins` 按全局客户端与插件 ID 保存首次通过 icydog 切换前的启停状态。写入原生注册表前先保存初值。用户通过 icydog 切换回原状态后删除对应记录。
- `created_paths` 记录新建的目标文件和目录。`created_sections` 记录由 icydog 在已有配置文件中添加的 MCP 区段。若 ZCode 已有 `mcp` 对象，则只记录新增的 `mcp.servers`。
- `uninstall_prepared` 为真时启动跳过绑定维护。用户在「整理指南」明确绑定 Agent 后解除该标记。
- `pending_archive` 仅在卸载归档期间记录备份目录的时间戳。若移动文件时中断，下次获取状态锁时会继续归档，完成后清除此字段。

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

节点 ID 使用稳定格式：`pkg:<package>`、`cfg:<config>`、`agent:<agent-id>`。布局文件缺失或损坏时用 dagre 重新计算（左到右三层：包 → 配置 → Agent；无连线的孤立节点也按类型对齐到对应列）。外部状态变化（如 Agent 调用 MCP `refresh` 整理）导致节点/连线增删时，会用 dagre 重排全部节点并保存坐标、自动适配视口，避免新节点叠在一起。

## 4. 写入各 Agent 的规则

| 包类型 | 写入方式 |
|---|---|
| skill | 包内每个 skill 分别在目标 skill 目录下创建目录链接：单 skill 包指向 `store/<package>/`，多 skill 包指向 `store/<package>/<skill-name>/`（链接名为子目录名）；Windows 用 NTFS junction，Unix 用 symlink |
| MCP | 在目标 MCP 配置文件里写入托管 server 条目，key 为 `icydog-<package>`（`icydog-` 前缀即托管命名空间） |

规则：

- 对每个 Agent，期望状态由它绑定的原子配置推导：skill 配置对应包内每个未停用 skill 的链接（单 skill 一个，多 skill 多个），MCP 配置对应一条托管配置项；多个原子配置互不影响。停用的配置与配置内停用的 skill 不进入期望状态，已有托管产物会被清理，绑定关系保留。
- 项目 Agent 只向可用的客户端写入新内容。写入前对所有生效目标统一校验冲突，任一目标冲突则整体不写入。skill 链接直接指向中央 store，MCP 合并写入各客户端的原生项目配置文件。
- **保留未托管内容**：Agent 配置文件中已有条目、环境变量等原样保留；只增删改 icydog 自己管理的条目。
- 目标位置已存在同名的非托管 skill 或 MCP 条目时，不覆盖，记为 `conflict`。
- **`icydog-` 前缀归 icydog 管理**：MCP 配置里任何以 `icydog-` 开头的 key 都视为托管条目，apply 会覆盖为期望内容或清理多余项；用户自定义的 MCP 不要使用该前缀。icydog 自身的 MCP 使用保留包名 `icydog`，托管 key 为不带前缀的 `icydog`：仅当 Agent 绑定了 `icydog` 包的配置时，内容与 `store/icydog/mcp.toml` 一致的 `icydog` 条目才按托管条目清理，手工修改过的 `icydog` 条目始终保留。
- **apply 失败不吞掉**：写入目标失败（如配置文件 JSON 损坏、`mcpServers` 不是对象）时 state 已保存不回滚，错误记入日志并在操作返回的 `GraphSnapshot.applyErrors` 中带回，桌面端弹出警告 toast，对应 Agent 状态标为 `conflict` 并在详情里显示原因。
- **已删除的项目目录不重建**：项目 Agent 的目标目录不存在时 apply 直接跳过，不创建目录也不写入产物，状态标为 `missing`（提示项目目录不存在）；目录恢复后下次 apply 自动补齐。
- 项目内生成的 skill 链接路径写入项目的 `.git/info/exclude`（若是 git 仓库），新增规则带 `# icydog: <path>` 标记。链接被清理时仅移除匹配的标记与规则，保留用户及旧版无标记的规则、原始字节及末尾换行格式。
- 写操作幂等：重复 `apply` 不产生变化；删除绑定或停用配置后，`apply` 清理遗留的托管链接和条目。
- 适配器解析全局客户端目录时必须经过 `icydog_core::target_sandbox_dir()`；返回 `Some(root)` 时把所有全局目标映射到该沙箱根目录下。

### 4.1 项目客户端检测与应用

每次检查或应用项目配置时，按项目目录逐个判断客户端是否可用。Windows 路径比较忽略大小写和分隔符差异。

| 客户端 | 检测依据 |
|---|---|
| Claude Code | `~/.claude.json` 的 `projects` 中有该目录的路径键。 |
| Kimi Code | `~/.kimi-code`（可由 `KIMI_CODE_HOME` 覆盖）下的 `projects.json` 中有匹配的 `root` 或 `additional_dirs`，或 `session_index.jsonl` 中有匹配的 `workDir`。 |
| Codex | 用户级 `$CODEX_HOME/config.toml`（默认 `~/.codex/config.toml`）中，该目录对应的 `[projects."<path>"]` 表明确设置了 `trust_level = "trusted"`。 |

icydog 绝不自动授予 Codex 项目信任。项目内的 `.codex/config.toml` 是项目 MCP 写入目标，其中的声明不能用来授信。仅创建目录、打开项目或绑定配置都不会使 Codex 项目受信任。

图快照中项目节点的 `projectClients` 列出可用客户端。已有启用内容且没有可用客户端时，项目保留绑定并显示 `pending`。用 Claude Code 或 Kimi Code 打开对应目录，或在 Codex 中明确信任该项目，再点击「应用」或执行 `icydog apply` 重新检测并写入。只读取图快照不会触发写入。

确认未打开的客户端不会收到新内容。其遗留托管链接和 MCP 条目会被标为 `drifted`，apply 会清理这些内容、只含空 `mcpServers` 的 `.mcp.json` 及空目录。未打开客户端的项目 MCP 配置损坏不会阻塞其他客户端写入。若用于检测的项目记录或信任配置无法读取或解析，保留该客户端已有的托管产物，避免误判为未打开而清理。

### 4.2 客户端路径

支持 13 种主流 skill / MCP 客户端。全局 skill 一律写入 `<客户端目录>/skills/`，全局 MCP 按各自原生格式写入：

| 客户端 | 全局目录 | 全局 MCP 配置（格式） | 项目 skill / MCP |
|---|---|---|---|
| `claude-code` | `~/.claude` | `~/.claude.json`（JSON `mcpServers`） | `.claude/skills/`、`.mcp.json` |
| `kimi-code` | `~/.kimi-code` | `~/.kimi-code/mcp.json`（JSON `mcpServers`） | `.kimi-code/skills/`、`.kimi-code/mcp.json` |
| `codex` | `$CODEX_HOME`，默认 `~/.codex` | `<客户端目录>/config.toml`（TOML `[mcp_servers]`，`headers` 写作 `http_headers`） | `.agents/skills/`、`.codex/config.toml`（仅受信任的项目） |
| `gemini-cli` | `~/.gemini` | `~/.gemini/settings.json`（JSON `mcpServers`，HTTP 用 `httpUrl`，无 `type`） | — |
| `grok-build` | `~/.grok` | `~/.grok/config.toml`（TOML `[mcp_servers]`） | — |
| `opencode` | `~/.config/opencode` | `opencode.jsonc` / `opencode.json`（JSONC，`mcp` 下的 `local` / `remote` 条目，既有 `mcp.servers` v2 布局时写入该处） | — |
| `hermes` | Windows `%LOCALAPPDATA%\hermes`，其他 `~/.hermes`；`HERMES_HOME` 可覆盖 | `config.yaml`（YAML `mcp_servers`，只替换该顶层 section） | — |
| `pi` | `~/.pi/agent`；`PI_CODING_AGENT_DIR` 可覆盖 | `mcp.json`（JSON `mcpServers`，不接受 SSE，名称仅字母数字 `_` `-`） | — |
| `minimax-code` | `~/.minimax`；`MINIMAX_DATA_DIR` / `MAVIS_DATA_DIR` 可覆盖 | `mcp.json`（JSON `mcpServers`，带 `type` 与 `enabled`） | — |
| `deepseek-harness` | `~/.dsh`；`DSH_HOME` 可覆盖 | `profiles/{web,desktop}/cordis.patch.yml`（存在时也写 `headless`、`acp`），以 `@deepseek-ai/dsh-mcp-client` 插件条目写入；名称限 1–32 位字母数字 `_` `-`，不接受 SSE | — |
| `antigravity` | `~/.gemini/config` | `mcp_config.json`（JSON `mcpServers`，带 `type`、`disabled: false`，不接受 SSE） | — |
| `oh-my-pi` | `~/.omp/agent` | `mcp.json`（JSON `mcpServers`，带 `type` 与 `enabled`） | — |
| `zcode` | `~/.zcode` | `cli/config.json`（JSON `mcp.servers`，带 `type` 与 `enabled`） | — |

已移除（不再支持、也不再出现在手动配置参考中）：GitHub Copilot CLI、WorkBuddy、CodeBuddy CLI、Qoder CLI，以及仅作参考的 Windsurf、VS Code (Copilot)、Cline、Roo Code、Qwen Code、Zed；state 中属于已移除客户端的 Agent（包括旧版按客户端拆分的项目级 Agent）会在加载时自动清理。

条目从 `store/<package>/mcp.toml` 的统一 JSON 清单投影到各客户端原生格式（`crates/core/src/mcp_config.rs`），整理接管时反向归一化（`type` 由字段推断）；未托管条目、注释（JSONC / YAML section / TOML 其余内容）都原样保留。客户端目录探测在真实 home 下进行（`~/.codex`、`~/.config/opencode`、`~/.gemini/config`、`%LOCALAPPDATA%\hermes` 等），非沙箱时对支持环境变量覆盖的客户端按覆盖目录探测（`KIMI_CODE_HOME`、`CODEX_HOME`、`HERMES_HOME`、`PI_CODING_AGENT_DIR`、`MINIMAX_DATA_DIR`/`MAVIS_DATA_DIR`、`DSH_HOME`）；只包含 `skills/` 树（由外部 skill 安装器创建）的目录不算已安装，空目录仍按“配置目录存在”视为已安装。加载时若某个已保存的全局 Agent 不再被探测到且只绑定了 icydog 自身的 MCP 配置（或没有绑定），会自动从 state 中清理。（`shortcut:` DSH 改写插件 patch 时会整体重排对应 YAML，其它 patch 的注释/锚点不保留。）

## 5. 架构

### 5.1 仓库结构

```
Cargo.toml                    # Rust workspace
crates/
  core/                       # 业务核心
  cli/                        # icydog 命令行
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
- `uninstall` 按接管记录恢复原件并移除后续分发的配置。`artifacts` 记录并回收新建的空文件和空目录。`legacy` 识别旧版 icedog 失效的自注册条目。
- `classify`：整理接管时识别 skill / MCP 的原仓库（skill-lock 文件、GitHub 搜索与文件树、npm / PyPI 元数据、名称前缀兜底）。
- `logging`：`tracing` 日志写入 `<state_dir>/logs/icydog.log.<日期>`（按天滚动，默认 `info`，`RUST_LOG` 可覆盖），只写文件不占 stdout/stderr，不影响 CLI JSON 与 MCP stdio；`read_recent` 读取最近的日志行。CLI 与桌面端启动时各初始化一次；桌面端启动时会先清空已有日志文件并写入一条启动记录，保证每次启动看到的是本次会话的日志。
- `adapters` 负责 13 种受支持客户端的路径解析、全局探测、项目客户端检测、链接、MCP 配置合并和状态检查。
- `mcp_config`：各客户端原生 MCP 配置文件的读写（JSON / JSONC / TOML / YAML / DSH profile patch）与条目格式投影（`render_entry` / `parse_entry`）。
- `plugins` 读取 Agent 的原生插件信息。对可编辑的本地开关，首次启停时在状态文件中记录原值，插件安装和移除仍由客户端管理（`ops::agent_plugins` / `ops::set_agent_plugin_enabled`，Tauri 命令 `agent_plugins` / `set_agent_plugin_enabled`）。支持以下全局客户端。
  - `codex` 合并账号插件与本地开关，按完整 ID 去重。排除内置组件、运行时插件和默认后台项。Codex 桌面端展示 Sound，但服务可能将 `audiogen` 标为默认分发。仅当远程清单确认已安装且未受工作区默认策略控制时，才将此项列入。
    - 仅在打开全局节点或重试时，通过隐藏的 `codex app-server --listen stdio://` 子进程发送 `initialize`、`initialized` 和 `plugin/installed`。不传项目路径，不创建会话。账号项的启停由 Codex 管理。缺少账号市场或旧版不支持该方法时，再用限定市场的 `plugin list` 查询。两种请求分别限时 12 秒，输出上限 4 MiB。
    - 查询失败时保留本地项。仅返回错误分类，不回传 Codex 的原始诊断。无法核实账号清单且没有本地项时显示「数量未知」。隔离环境不会启动 Codex，也不依据缓存推断已安装状态。
    - 本地开关通过 `adapters::client_root` 定位到 `$CODEX_HOME/config.toml`（默认 `~/.codex/config.toml`）。只允许切换已有显式布尔值的 `plugins."name@marketplace".enabled`。忽略 `_default` 和仅含 MCP 设置的条目。下载缓存中的清单仅补充名称、简介或版本，不能单独证明插件已安装。
    - 切换时只替换布尔值的原始字节区间，保留 UTF-8 BOM、换行、注释和其他设置。解析失败、文件非普通文件或写前发现内容变化时停止写入。项目配置和工作区策略可能覆盖用户设置。参见 [Codex 配置参考](https://developers.openai.com/codex/config-reference/)。
  - `claude-code`：读 `~/.claude/plugins/installed_plugins.json`，启停写 `~/.claude/settings.json` 的 `enabledPlugins[id]`。
  - `kimi-code`：读 `~/.kimi-code/plugins/installed.json` 的 `plugins[]`，启停写同级 `enabled`。
  - `opencode`：读 `~/.config/opencode/opencode.json(c)` 的 `plugins` 数组，按官方顺序语义计算启停：字符串是指令（`-` 前缀禁用，支持 `*` 与 `.*` 通配，后者覆盖前者），对象条目（`{package, options}`）视为启用声明且保留 `options`；启停时移除该插件的显式指令并在末尾追加启用/禁用指令（压过前面的通配指令），通配指令本身不列成插件（`shortcut:` JSONC 写回按纯 JSON 输出，不保留注释）。
  - `gemini-cli`：读 `~/.gemini/extensions/<name>/gemini-extension.json`，启停写 `~/.gemini/extensions/extension-enablement.json` 的 `overrides`（停用追加 `!/*`，启用移除匹配根路径的规则）。
  - `pi`：读 `~/.pi/agent/settings.json` 的 `packages` 数组，停用把该条目改为四类资源过滤均为空数组的对象（`shortcut:` 会覆盖原有过滤条件），启用移除空过滤。
  - `hermes`：扫描 `~/.hermes/plugins/<name>/plugin.yaml`（或 `plugin.json`），启停改 `~/.hermes/config.yaml` 的 `plugins.enabled` / `plugins.disabled`（`shortcut:` YAML 重写不保留注释）。
  - `oh-my-pi`：读 `~/.omp/agent/config.yml`（或已有 `config.yaml`）的 `extensions` 数组，启停改 `disabledExtensions` / `enabledExtensions`（`shortcut:` YAML 重写不保留注释）。
  - `zcode`：按官方文档的插件结构扫描 `~/.zcode/cli/plugins/cache/<marketplace>/<plugin>/<version>/`（取最新版本，清单优先 `.zcode-plugin/plugin.json`，回退 `.claude-plugin/plugin.json`），id 为 `<plugin>@<marketplace>`；启停写 `~/.zcode/cli/config.json` 的 `enabledPlugins[id]`，未设置视为启用（与 ZCode 内置插件默认启用一致；`shortcut:` 开关键名按 Claude 兼容格式推断，官方文档只说明开关存于 `config.json`，待安装 ZCode 后核实）。
  - 未接入（没有可验证的原生插件注册表）：`grok-build`、`minimax-code`、`deepseek-harness`、`antigravity`；它们与项目级 Agent 返回 `supported = false`，抽屉里显示「暂不支持插件管理」。
- `graph`（在 ops 中）：由 state 与适配器检查结果生成完整图快照。

### 5.3 CLI

```text
icydog add <path-or-git-url> [--name <name>] [--path <subpath>]
icydog package list
icydog package delete <package>
icydog config create <name> <package>
icydog config enable <name>
icydog config disable <name>
icydog config rename <name> <new-name>
icydog config skill <name> <skill> [--disable]
icydog config delete <name>
icydog agent list
icydog agent add --project <path>
icydog agent bind <agent-id> <config>
icydog agent unbind <agent-id> <config>
icydog agent delete <agent-id>
icydog apply [--agent <agent-id>]
icydog status [--json]
icydog doctor [--fix] [--json]
icydog ui
icydog mcp
```

v0.1.6 起，「整理指南」只做本机 Agent 检测、绑定和复制指令。用户先在目标全局 Agent 旁点击「绑定」，完全退出并重启该客户端，发送「请调用 icydog 的 `refresh` 工具，整理本机所有已检测到的全局 Agent 的 Skill 和 MCP，并列出新增项和冲突。」桌面和 CLI 均无直接整理入口。「应用」只同步既有绑定。整理会恢复已忽略的全局 Agent，逐项保存接管记录，以便某个客户端配置损坏时保留其他已完成的操作。

接管只处理全局客户端。Codex 桌面端自带的 `node_repl` 由其安装路径和来源识别，整理时排除，手工同名服务仍可接管。`codex_repl::release_on_refresh` 仅在旧版存在原始记录、包来源指向 Codex 配置、快照未被修改且该配置启用并只绑定本机 Codex 时归还。优先保留 Codex 已更新的内置项，遇到冲突不覆盖。Skill 导入 `store` 后，先保存接管记录，再把原目录移至 `original-skills/<client>/<skill>/`。原目录无法移动时保留原件。MCP 则按客户端分别保存原始键名与条目值，确认条目仍与读取时一致后才替换。即使多个客户端复用同一个包，每个客户端仍有独立的恢复记录。

Codex 全局 Skill 扫描包括 `$CODEX_HOME/skills/`（默认 `~/.codex/skills/`）和 `~/.agents/skills/`。共享目录始终基于 `AdapterEnv.home`，不跟随 `CODEX_HOME`。跳过隐藏目录、链接、两处同名项，以及带 Git 数据或不可安全接管的目录。`adopted_skills` 与 `original-skills/` 用 `codex-shared` 区分共享来源。它只用于恢复记录。画布仍只有一个 Codex 全局节点。启停、还原和卸载保留原目录归属，项目路径仍为 `<项目>/.agents/skills/`。

桌面程序内置 stdio MCP 服务，使用换行分隔的 JSON-RPC 2.0 消息。支持 `get_status`、`refresh`、`import_package`、`create_config`、`set_config_enabled`、`bind_config`、`unbind_config`、`connect_config_to_project`、`delete_config`、`delete_package`、`apply`、`doctor`，全部薄封装 `ops` 并共用同一状态目录与文件锁。

桌面端启动仅调用 `ops::maintain_self_mcp` 维护旧绑定。首次启动、检测到新客户端或用户解绑后均不自动绑定。`self_mcp_status` 只读。`register_self_mcp(client)` 调用 `ops::bind_self_mcp`，核对客户端和冲突，创建保留的 `icydog` 包及同名配置，在选定的全局客户端写入 `icydog` 条目。恢复停用的共享配置时也恢复它在其他客户端的已有绑定。升级时只迁移可核验的旧启动命令，手改条目保留并报告冲突。停用或解绑移除匹配的托管条目。

原生全局条目的启动参数为 `mcp --agent <client>`。`refresh` 的客户端标识来自启动参数，不接受工具入参指定。`ops::refresh_from_mcp` 在状态锁内检查清理标记、检测结果、该全局 Agent 的启用绑定和与当前可执行文件相符的原生条目。未绑定、已停用、已解绑、配置被外部改写或不带客户端标识的会话均不能整理。此检查约束本机配置流程，不提供进程身份认证。项目级 MCP 和独立 `icydog mcp` 会话仍可查询状态。`tools/list` 只记录工具数量。

### 5.4 Tauri 桌面端

- 前端只通过 `invoke` 调用命令，不直接读写文件；目录选择用 `dialog` 插件，打开目录由 Rust 端 `opener` 插件完成。前端能力只授予 `dialog:allow-open` 与窗口控制权限（`core:default` 已含事件监听），不授予未在前端使用的 `opener:*` 权限。
- 后台每 800ms 检查 `state.toml` 的修改时间与大小，通过 `state-changed` 通知前端重新读取。写入期间的事件合并到操作结束后处理。文件变动与交互操作共用增量布局。保留有效的坐标，新节点按列寻找空位。原布局重叠、连线反向或无合法插入空间时才会自动重排。「重新排列节点」可手动重排。
- Windows 桌面入口按配置中心的规范路径创建会话内命名事件。再次打开相同目录会通知已有进程显示主窗口。MCP 与卸载清理命令在桌面入口前分流。空库引导页与托盘都能从快照打开 Agent 详情。
- 导入结果的 `createdConfig` 只在新建 MCP 配置时返回名称。应用与诊断将 `empty` 视为正常状态，`pending` 单独提示。写入期间，创建配置和连接弹窗阻止重复提交及关闭，失败后保留输入。
- 替换 MCP 快照前检查绑定目标的可达性与同组配置冲突。写入只接受目标值或可核实的旧值，保留手动修改的同名条目。未登记的同名目录和 Windows 大小写别名不得用作更新目录。预检无法保证跨文件事务性，写入期间仍要处理磁盘故障和并发修改。
- 常驻托盘：关闭主窗口（包括标题栏关闭按钮）只隐藏窗口不退出；Windows 上托盘图标左键恢复主窗口、右键打开面板；macOS 上菜单栏图标左键和右键都打开面板，点击 Dock 图标通过 `RunEvent::Reopen` 恢复主窗口；macOS 启用 `app.macOSPrivateApi`（`tauri` 的 `macos-private-api` 特性）以支持透明托盘窗口，并注册最小 app / Edit 菜单让 Cmd+C/V/X/A/Z/Q 在 WebView 内生效。右键不弹原生菜单，而是弹出独立的面板窗口 `tray`（`index.html?view=tray`，无边框、透明画布、无系统阴影、置顶、不进任务栏，前端 `TrayPanel.vue` 渲染，样式参考 cc-switch：卡片实色 `#ebebed`/`#242428` + 1px 内描边，12px 圆角）。弹出流程：点击事件记录托盘图标物理矩形并通知前端 `tray-shown`，前端刷新 `get_graph` 并回报内容高度（`tray_resize`），Rust 按图标所在显示器的工作区和图标矩形居中定位到图标正上方（6px 间距，向上/向下及左右均做边界钳制），Windows 用 `SetWindowRgn` 把窗口裁剪成与卡片一致的圆角区域（macOS 依赖透明窗口 + CSS 圆角）后再显示并聚焦，避免出现未裁剪的透明画布或闪烁；内容变化时只更新尺寸和区域。失焦或 Esc 自动隐藏；350ms 内的失焦隐藏后的右键抬起视为关闭（右键开/关切换）。点击某个 Agent 调用 `tray_open_agent`：隐藏面板、恢复主窗口并发出 `open-agent` 事件，前端选中该节点、居中画布并展开检查抽屉。主题和语言通过 localStorage 的 storage 事件在主窗口与面板窗口间同步。
- 涉及文件系统、锁等待或 git 的命令统一使用 `async` + `spawn_blocking`，避免阻塞主线程/WebView。
- 生产与开发 CSP 在 `tauri.conf.json` 的 `app.security` 中配置：仅允许自身脚本/样式（`style-src` 含 `unsafe-inline` 以支持 Vue Flow 与动态样式）、本地字体、`data:` 光标图片，以及 Tauri IPC（`ipc: http://ipc.localhost`）与 Vite HMR 连接。
- 「还原所有配置」调用 `ops::restore_all`，将已分发的 Skill 链接替换为本地实体目录，移除托管的 MCP 条目和项目的 Git 排除标记。每个成功还原的 Agent 都会清空绑定，失败项保留绑定供重试。此操作适用于想继续使用已分发 Skill 的用户。卸载流程使用下节的独立命令。
- 命令：`get_graph`、`get_state_dir`、`open_state_dir`、`open_store_dir`、`open_agent_dir`、`import_package`、`check_package_update`、`create_config`、`rename_config`、`set_config_enabled`、`set_config_skill_enabled`、`delete_config`、`delete_package`、`delete_agent`、`bind_agent_config`、`unbind_agent_config`、`add_project_agent`、`connect_config_to_project`、`apply_all`、`doctor`、`restore_all`、`prepare_uninstall`、`load_layout`、`save_layout`、`read_logs`、`self_mcp_status`、`register_self_mcp`。
- 写命令在状态文件锁内更新状态并按需执行 apply。还原和卸载清理均跳过后续 apply，避免重新写入刚刚移除的内容。

### 5.5 卸载前清理（v0.1.3）

先退出各 Agent。使用自定义 `ICYDOG_HOME` 或客户端目录时，需在原用户和相同环境下运行清理。卸载后，用户需要在各客户端自行配置通过 icydog 新增的 Skill 和 MCP。

- **Windows** 在系统设置中卸载时，NSIS 的 `NSIS_HOOK_PREUNINSTALL` 在用户确认后调用桌面程序的 `--prepare-uninstall`。该入口在 Tauri 启动前执行。静默或被动卸载也执行清理。启动失败或清理返回非零退出码时中止卸载，保留程序以供重试。就地更新和安装程序触发的重装跳过清理。
- **macOS** 在 icydog 中打开「设置 → 卸载前清理 → 查看卸载前清理选项」，选择「清理并退出」。成功退出后再将 `icydog.app` 移到废纸篓。直接拖到废纸篓不会触发清理。Windows 也可先在设置里执行这一步。

两种入口共用 `ops::prepare_uninstall`。没有状态文件时直接返回，避免猜测哪些配置属于 icydog。有状态文件时按以下顺序处理。

1. 在状态锁内先保存 `uninstall_prepared = true`，避免失败后重启又触发自注册。调用 `legacy::retire` 识别已失效的旧版自注册条目。仅在旧程序路径、启动参数和原生条目符合旧版注册特征且程序已经不存在时清理 `icedog`。处理 `icydog-icedog` 还需匹配旧包的接管证据。同名自定义条目保留。
2. `uninstall::restore` 遍历所有支持的全局客户端。对于每个客户端，先根据 `original_plugins` 恢复自 v0.1.3 起通过 icydog 切换过的原生插件。只恢复启停状态，跳过已移除或已恢复原状态的插件。清理不会安装或删除插件，旧版没有记录的开关保持现状。
3. 在每个全局客户端恢复该客户端接管前的 Skill 目录和 MCP 原始键名与选项。若用户通过托管链接直接修改了 Skill，可通过快照摘要识别的编辑会保留。从所有全局客户端和仍存在的已登记项目中移除指向 store 的托管链接、与包清单匹配的托管 MCP 条目（包括自身注册）以及带标记的 Git 排除规则。即使项目已不再受信任，也会处理先前写入的内容。
4. `artifacts::cleanup` 只回收记录在案、仍属有效目标的空目录和仅含空配置结构的文件。对已有文件，仅移除 icydog 新增且已清空的 MCP 区段，保留原有区段和用户内容。
5. 清理完成后，将原有的 `state.toml`、`store/`、`original-skills/` 和 `ui-layout.json`（如存在）备份到配置中心的 `uninstalled-<timestamp>/` 目录。新状态仅保留卸载清理的标记。重新启动或安装后不会自动加载这些备份，旧包、配置、项目和绑定不会重新出现在画布上。若决定继续使用 icydog，可在「整理指南」绑定 Agent 并重新配置。

遇到同名冲突、原件缺失或写入失败时应先处理错误再重试。已完成的文件操作不会整体回滚，重复清理可以识别已经恢复的原件。

v0.1.2 及更早版本缺少完整接管记录。对于 `legacy_packages`，可以根据本地来源路径判断原客户端。若来源已转为 GitHub 且没有提交记录，仅在恰有一个全局绑定时尝试从现有快照恢复。原生选项和来源可能已丢失，不能将所有后续绑定都当成原件。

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

- v0.1.4 起，Windows 当前用户安装使用 NSIS 完成页的勾选回调启动应用，失败时显示启动路径。主窗口先显示，托盘失败时允许正常关闭。启动与首次读取共用一次后台 MCP 绑定维护。核心层的 Git、gh 与 curl 统一走 `process::background`，Windows 使用 `CREATE_NO_WINDOW`，辅助命令从空设备读取 stdin。
- 写操作通过 `beginAction` / `endAction` 防止重复提交。连接面板的重新检测只读取图快照。诊断默认传 `fix=false`，明确选择重新应用时才执行全量同步并复查。更新操作会替换快照并同步绑定，只有仓库与独立的本地目录提供更新入口，下载后在状态锁内复核来源和摘要。
- 顶部工具栏提供 **整理指南、诊断、日志、设置、应用**。日志可独立重新读取。整理指南不扫描 Skill。仅已绑定的全局 Agent 调用 MCP `refresh` 时会重新检测本机全局 Agent（恢复此前删除的全局 Agent），并把本机全局目录里已有、尚未托管的 skill 与 MCP 接管进来：`<client>/skills/<name>` 的真实目录（含 `SKILL.md`，跳过含 `.git`、链接、特殊文件或无法遍历的目录）导入 store 并另存原目录，生成包和 `<name>-default` 配置并绑定到该 Agent，由 apply 在原位置创建指向 store 的链接；全局 MCP 文件里不带 `icydog-` 前缀的条目写成 `store/<name>/mcp.toml`，从原文件删除原 key 后由 apply 以 `icydog-<name>` 写回（注意 key 会改名，其他工具若引用旧 key 需同步更新，日志会记录每次接管的改名）；不同客户端同时配置了同名同内容的 MCP（含 Codex TOML、Gemini JSON、OpenCode local 等原生格式）时，后扫描的客户端会复用已有的包和配置并绑定到自己的全局 Agent，内容不同则跳过保留原条目；包名/配置名/技能名冲突或名称不合法的条目跳过。重复整理是幂等的。
- 整理时的来源分类（`crates/core/src/classify.rs`，通过系统 `curl` 查询，可用 `GITHUB_TOKEN` 提高限额）：
  - skill 先看 `~/.agents/.skill-lock.json`：`github`/`git` 条目按仓库合并（单 skill 包取 skill 名与 `skillPath` 所在目录，多 skill 包取仓库名与共同父目录），`well-known` 条目按站点合并（包名取共同名称前缀，否则取域名），来源记为本地。
  - 其余 skill 在 GitHub 搜索仓库（按名称独特性从高到低，取前 3 个），读取仓库文件树，找出包含 `*/<skill>/SKILL.md`（或根 `SKILL.md` 且与仓库同名）的仓库，选覆盖最多待分类 skill 的父目录作为 `github: <repo>/<path>` 来源，并把该仓库覆盖的其他 skill 一并归入同一多 skill 包（包名取仓库名）。
  - 仍未匹配的按名称前缀兜底：至少 3 个字符的共同前缀（如 `apifox-*` → `apifox`）合并为本地多 skill 包，其余各自为本地单 skill 包。
  - MCP 条目按启动命令查 npm registry（`npx`/`bunx`/`pnpm dlx` 等取包名，去版本号）或 PyPI（`uvx`/`pipx` 等取包名）元数据中的仓库地址，找到 GitHub 仓库则来源记为 `github: owner/repo`，否则保持本地来源。网络或限额失败时回退到前缀/本地来源，不影响整理。
- 中间画布：首次进入且没有任何包时画布为空，用同色系浅一层底色和提示文字说明“右键添加包”，节点列表为空。
- 右键画布弹出菜单，选项为「添加包」；点击后打开导入对话框，可输入地址、选择本地文件夹，可选包名；目录下有多个 skill 子目录时会合并成一个多 skill 包。
- 包和配置节点右侧有尾巴（source handle）；Agent 与项目节点只有左侧的入连接点，没有尾巴，不能从它们再向外连接。从尾巴拉线松开会在鼠标位置弹出操作选项：
  - 包：新建配置、查看详情
  - 配置节点可启用或停用配置、打开配置面板、连接到项目或连接到 Agent。「连接到项目」会为所选目录创建或复用项目 Agent 并绑定配置，按第 4.1 节的规则检测可用客户端。「连接到 Agent」弹窗列出可绑定的全局 Agent。「重新检测」只读，不接管内容。绑定后对该 Agent 全局生效。
  - 拖到目标节点上松开时，菜单顶部优先给出“配置 → Agent 绑定”等直达操作。
- 点击节点或连线打开右侧 Sheet 抽屉：展示详情、状态、绑定列表、启停开关等；配置抽屉中按包内 skill 列出名称与描述，每个 skill 一个开关决定是否启用；配置名旁的铅笔按钮可重命名配置（同步更新已绑定 Agent 的引用）；每个节点抽屉底部有删除按钮，点击后先弹出确认对话框再执行；连线抽屉中 apply 连线可解除绑定。Agent 抽屉在「已绑定配置」下方展示「插件管理」（所有 Agent 都会显示，未接入的客户端显示暂不支持）：展示插件名称、版本、ID 和描述。全局 Codex 的账号插件显示启停状态和「在 Codex 中管理」提示。可编辑的开关直接改写客户端原生插件配置（Codex 用户级 `config.toml` 的 `plugins."name@marketplace".enabled` / Claude Code `settings.json` 的 `enabledPlugins` / Kimi Code `installed.json` 的 `enabled` / OpenCode `plugins` 数组 / Gemini CLI `extension-enablement.json` / Pi `settings.json` 的 `packages` / Hermes `config.yaml` 的 `plugins.enabled` / Oh My Pi `config.yml` 的 `disabledExtensions` / ZCode `config.json` 的 `enabledPlugins`），保存后回读开关并确认结果。插件较多时可按名称或 ID 搜索，读取失败可在抽屉中重试。通过 state 保存首次切换前的值供卸载清理恢复，无需 apply。
- 首次启动显示绑定引导。「设置」提供界面偏好、配置中心、icydog MCP 绑定、还原与卸载清理。无客户端时提示安装并打开一次，冲突时保留条目，成功后提供可复制的指令。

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

前置依赖：Rust stable（Windows 用 MSVC 工具链，macOS 用 Xcode Command Line Tools）、Node.js 最新稳定版、pnpm 最新稳定版；Windows 需要 Tauri v2 的 WebView2 与构建工具。桌面端支持 Windows 与 macOS（macOS 打包使用 `pnpm tauri build`，尚未配置签名与公证）。所有工具链与依赖采用搭建时的最新稳定版；提交 `pnpm-lock.yaml` 与 `Cargo.lock`。

```bash
# Rust 核心与 CLI
cargo test --workspace
cargo run -p icydog-cli -- --help

# 桌面端
cd apps/desktop
pnpm install
pnpm tauri dev
pnpm build
```

开发模式默认使用 `~/.icydog-dev`，`<state_dir>/targets` 沙箱仅隔离全局写入。客户端探测和项目记录读取仍使用真实 home，项目写入仍指向所选目录。隔离测试应使用 `AdapterEnv::for_test` 和临时项目。CSP 已配置，发布前补齐正式图标与版本号。

## 8. 测试

- core 单元测试：目录/沙箱解析、junction 往返、非托管目录识别。
- 项目客户端检测应覆盖 Claude Code 和 Kimi Code 的打开记录、Codex 的用户级显式信任与项目内声明无效、`pending` 之后重新应用、`projectClients` 列表、未打开客户端的遗留配置与空目录清理，以及检测记录损坏时保留托管内容。
- 集成测试（临时目录）：本地 skill/MCP 完整流程（导入、建配置、项目 Agent、绑定、写入、停用清理、重新启用、冲突、引用保护）、按相对引用自动合并多 skill 包并多链接写入、同名包重导更新、删除 Agent 清理并隐藏全局 Agent（含自身 `icydog` MCP 条目移除）、还原所有配置（托管链接还原为实体目录、托管 MCP 条目移除、项目 exclude 清理、绑定清空、幂等）、单客户端配置损坏时整理仍保留已接管的 skill、已下线客户端 Agent 从 state 清理、旧版四层 state 迁移、原生插件的列出与启停（Codex 含同名插件、格式保留、拒写无效配置和卸载还原、Claude Code、Kimi Code、OpenCode 含通配与对象选项、Gemini CLI、Pi、Hermes、Oh My Pi、ZCode，保留配置文件其余字段）、不支持客户端的 `supported = false`。
- 卸载测试使用 `AdapterEnv::for_test` 和临时目录，覆盖原件恢复、跨客户端分发、项目清理、插件开关复原与已移除插件跳过、仅移除新增的空 MCP 区段、保留用户改动、冲突后重试与旧版迁移。Windows 安装包验证应在隔离环境分别检查普通卸载、静默卸载、清理失败、更新和同版本重装。
- 前端：`pnpm build`（vue-tsc + vite build）验证类型与打包。

## 9. 已知限制 / 后续

- 没有版本历史/回滚界面；重复导入同名包会更新到仓库最新 tag（或默认分支 HEAD）。
- 链接创建失败时的复制模式回退、cc-switch 之外的 IDE 适配器（Cursor 等）尚未实现。
