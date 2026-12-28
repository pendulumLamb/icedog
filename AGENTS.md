# AGENTS.md

icydog 是本地 coding agent 的 skill / MCP 集中管理控制台。包统一安装到中央 store，按 **包 → 原子配置 → Agent** 三层关系路由到各客户端的全局配置，以及 Kimi Code、Claude Code 和 Codex 的项目配置。桌面端（Tauri v2 + Vue 3）用节点连线图展示和操作，CLI 与桌面端共享 `crates/core` 的全部逻辑。

模型、磁盘布局、写入规则、CLI 命令表的完整细节见 [docs/development.md](docs/development.md)。官网为 <https://icydog.wylong.uno>。改行为时同步更新该文档和 `README.md`、`README.zh-CN.md`、`README.zh-TW.md`、`README.ja.md` 的对应能力说明。

## 仓库结构

- `crates/core`：全部业务逻辑。
  - `model.rs` 数据类型与图快照；`state.rs` 读写 `state.toml`、文件锁、旧版迁移；`store.rs` 导入暂存、digest、来源/启动命令解析；`ops.rs` 所有写操作与 `build_graph`；`adapters.rs` 客户端路径解析、链接、MCP 合并、状态检查；`mcp_config.rs` 各客户端原生 MCP 文件格式（JSON / JSONC / TOML / YAML / DSH profile）与条目投影。
- `crates/cli`：`icydog` 命令行，clap 解析后直接调用 `ops`。
- `apps/desktop/src-tauri`：Tauri 命令层薄封装，全部 `async` + `spawn_blocking` 调 `ops`。
- `apps/desktop/src`：Vue 3 前端。`api.ts` 是 invoke 类型与包装，`stores/graph.ts` Pinia store，`lib/layout.ts` dagre 布局，`lib/i18n.ts` 中英文案与错误本地化，`components/ui` 是 shadcn-vue 生成组件。
- `crates/core/tests/flow.rs`：核心集成测试（`TempDir` + `AdapterEnv::for_test`）。

## 常用命令

```bash
cargo test --workspace
cargo run -p icydog-cli -- --help

cd apps/desktop
pnpm install
pnpm tauri dev
pnpm build          # vue-tsc 类型检查 + vite 打包
```

手动验证 CLI 时用 `ICYDOG_HOME` 隔离状态目录。它不会隔离客户端探测和项目目录。需要隔离项目记录时，用 `AdapterEnv::for_test` 和临时项目做集成测试。

```bash
ICYDOG_HOME=/tmp/icydog-dev cargo run -p icydog-cli -- status
```

## 硬性约束

- **逻辑只写在 core**：CLI 与 Tauri 命令不得自行读写状态文件或实现业务规则；新操作先在 `ops.rs` 实现。
- **写操作加锁**：修改 state 一律走 `state::with_state_lock`；影响 Agent 产物的变更通过 `save_and_apply` 在持锁期间保存并 apply（重命名配置等不改变产物的可传 `auto_apply=false`），返回最新 `GraphSnapshot`。读操作走 `load_detected`，会自动探测全局 Agent。
- **事实来源**：`state.toml` + `store/<package>/` 快照；`ui-layout.json` 只是 UI 布局，可删除重建。边只有 `select`（包 → 配置）和 `apply`（配置 → Agent），全部由状态推导。
- **开发/生产隔离**　`ICYDOG_HOME` 优先，debug 构建默认 `~/.icydog-dev`。全局 Agent 写入目标默认沙箱到 `<state_dir>/targets`，只有 `ICYDOG_ALLOW_REAL_TARGETS=1` 才允许写入真实全局配置。客户端探测和项目记录读取仍使用真实 home，项目写入目标仍是所选目录。适配器解析全局目录必须经过 `AdapterEnv`（内部走 `target_sandbox_dir()`）。
- **只动托管内容**　skill 只管理指向 store 的链接（Windows junction / Unix symlink）。MCP 按客户端原生格式管理 `icydog-` 前缀的 key，裸 `icydog` 条目按自注册规则处理。已有同名非托管条目绝不覆盖，记为 `conflict`。apply 必须幂等，并清理多余的托管产物。托管内容没变化时不写用户的 MCP 配置文件。停用的配置或 skill 不进入期望状态，但保留绑定关系。
- **项目客户端检测**　项目 Agent 的 `client = "*"`。Kimi Code 根据 `~/.kimi-code/` 下的 `projects.json` 或 `session_index.jsonl` 判断是否打开过该目录。Claude Code 检查 `~/.claude.json` 的 `projects`。Codex 只依据用户级 `$CODEX_HOME/config.toml`（默认 `~/.codex/config.toml`）中 `[projects."<path>"]` 下的 `trust_level = "trusted"`。项目内的 `.codex/config.toml` 只用于写入 MCP 条目，不能作为信任依据。Codex 项目 skill 链接写入 `.agents/skills/`。绝不自动授信。
- **项目状态与清理**　图快照的 `projectClients` 列出可用客户端。有启用内容但没有可用客户端时，保留绑定，显示 `pending`，提示用户打开或信任项目后点击「应用」。确认未打开的客户端只清理遗留托管产物。项目记录读取或解析失败时，保留该客户端的托管产物，禁止按未打开处理。
- **保留未托管内容**：Agent 配置里的其他条目、环境变量原样保留。项目内写入的链接路径同步维护 `.git/info/exclude`。
- **跨平台**：路径写入 state 前用 `store::path_string` 去掉 `\\?\` 前缀；包名/配置名校验统一用 `store::validate_package_name`（含 Windows 保留设备名）。
- **state schema**：改 `State` 结构要 bump `SCHEMA_VERSION`，并在 `state.rs` 保留旧格式的加载迁移（参考 legacy `versions` 迁移）。
- **前端不碰文件系统**：只通过 `api.ts` 的 `invoke` 调后端；目录选择用 `dialog` 插件，打开目录由 Rust 端 opener 完成；`capabilities/default.json` 只授予实际用到的权限。CSP 禁止外链脚本/样式/字体，只能用本地资源（字体走 `@fontsource-variable/geist`）。

## 常见改动路径

新增一个操作（以写操作为例）：

1. `crates/core/src/ops.rs` 加函数：加锁 → 校验 → 改 state → `save_and_apply` → `build_graph`。
2. `apps/desktop/src-tauri/src/lib.rs` 加 `#[tauri::command] async fn`（用 `run_blocking` 包住 core 调用），并注册进 `generate_handler!`。
3. `apps/desktop/src/api.ts` 加 TS 类型与 `invoke` 包装（前端参数用 camelCase，Tauri 自动映射到 Rust 的 snake_case）。
4. 前端组件用 `store.runAction(() => apiFn(...), toast)`，返回的快照直接替换 store。

新增客户端适配器：改 `adapters.rs` 的 `supported_clients`、`client_label`、`skill_dir_for`、`mcp_config_path_for`、`detect_global_clients`；同时更新 `i18n.ts` 文案和 `docs/development.md`。

前端约定：

- Vue 3 `<script setup>` + TS（strict，`@` 别名指向 `src`）；节点 ID 为 `pkg:<name>`、`cfg:<name>`、`agent:<id>`。
- 新增界面文案必须同时加到 `lib/i18n.ts` 的 `zh` 和 `en`（`en` 受 `Record<keyof typeof zh, string>` 约束）；新增会展示给中文用户的 Rust 错误消息，同步 `zhErrorPatterns`。
- `components/ui` 是 shadcn-vue 生成代码，按 `components.json` 配置增补而非手改；业务组件放 `components/` 与 `components/nodes/`。

## 测试与提交

- 核心行为改动必须在 `crates/core/tests/flow.rs` 补集成测试（`AdapterEnv::for_test` + 临时目录，不碰真实 home）。
- 提交前跑 `cargo test --workspace` 和 `cd apps/desktop && pnpm build`。
- 提交信息用中文，沿用 `feat：…` / `fix：…` 风格。
