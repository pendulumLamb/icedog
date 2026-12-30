<div align="center">
  <img src="docs/assets/logo.webp" alt="icydog logo" width="112" />
  <h1>icydog</h1>
  <p><strong>本機 Coding Agent 的 Skill 與 MCP 集中控制台。</strong></p>
  <p>內容只安裝一次到中央 store，依「套件 → 設定 → Agent」三層關係分發，<br/>在視覺化畫布中統一管理本機 13 個 Coding Agent。</p>
</div>

<p align="center">
  <a href="https://icydog.wylong.uno"><img alt="官網" src="https://img.shields.io/badge/website-icydog.wylong.uno-2563eb?style=flat-square" /></a>
  <img alt="平台" src="https://img.shields.io/badge/platform-Windows%20%7C%20macOS-111827?style=flat-square" />
  <img alt="Rust" src="https://img.shields.io/badge/Rust-2024-dea584?style=flat-square&logo=rust&logoColor=white" />
  <img alt="Tauri" src="https://img.shields.io/badge/Tauri-2-24C8DB?style=flat-square" />
  <img alt="Vue" src="https://img.shields.io/badge/Vue-3-42b883?style=flat-square&logo=vuedotjs&logoColor=white" />
  <a href="LICENSE"><img alt="Apache License 2.0" src="https://img.shields.io/badge/license-Apache--2.0-2563eb?style=flat-square" /></a>
</p>

<p align="center">
  <a href="./README.md">English</a> · <a href="./README.zh-CN.md">简体中文</a> · <strong>繁體中文</strong> · <a href="./README.ja.md">日本語</a>
</p>

<p align="center">
  <a href="https://icydog.wylong.uno"><strong>官網</strong></a> ·
  <a href="#安裝"><strong>下載</strong></a> ·
  <a href="docs/development.md"><strong>文件</strong></a>
</p>

![icydog 桌面端](docs/assets/app.webp)

## 為什麼是 icydog

每個 Coding Agent 都把 skill 與 MCP 服務放在不同目錄、使用不同格式儲存。同一個 skill 或 MCP 在五個用戶端各裝一份，既佔空間又容易不同步，解除安裝時還會留下失效連結與設定項目。

icydog 把每個套件的內容只在中央 store 保存一份，其餘都是投影：

```text
套件（內容快照） ──▶ 設定（原子開關） ──▶ Agent（全域 / 專案）
```

skill 透過目錄連結分發到各用戶端；MCP 合併寫入各用戶端原生設定格式，icydog 只新增、修改或刪除自己管理的項目。

## 功能

- **統一的套件倉庫** — 支援從本機目錄、git / GitHub 倉庫或啟動命令（如 `npx -y tavily-mcp`）匯入 skill（`SKILL.md`）與 MCP（`mcp.toml`）。多 skill 倉庫自動歸為一個套件，遠端來源預設取最新穩定 tag，重複匯入會原地更新。
- **原子設定** — 一個設定只對應一個套件，可啟用 / 停用，可綁定多個 Agent。skill 設定可逐一開關具體 skill；MCP 套件只有一個與套件同名的設定。
- **視覺化控制台** — Tauri v2 + Vue 3 桌面端把套件、設定、Agent 畫成節點連線圖。從節點尾巴拖線即可綁定，右側抽屜檢視狀態，apply 後即時看到託管產物變化；外部修改 `state.toml` 時畫布會自動重新整理。
- **支援 13 個 Agent** — Claude Code、Kimi Code、Codex、Gemini CLI、Grok Build、OpenCode、Hermes Agent、Pi、MiniMax Code、DeepSeek Harness、Antigravity、Oh My Pi、ZCode；依用戶端原生格式寫入 JSON、JSONC、TOML、YAML 或 DeepSeek Harness profile。
- **接管既有設定** — 已綁定的 Agent 依指示呼叫 `refresh`，檢查所有偵測到的本機全域 Agent，把既有的全域 skill 與 MCP 項目匯入為套件與設定，並依 `.skill-lock.json`、GitHub 倉庫內容或名稱前綴歸類 skill；MCP 項目透過 npm / PyPI 中繼資料反查來源倉庫。含 Git 中繼資料、連結或無法讀取內容的 skill 留在原處。
- **專案層級 Agent** — 一個專案只需綁定一次設定。Claude Code 和 Kimi Code 需各自開啟過該目錄，Codex 則需你明確信任該專案。
- **只動託管內容** — 既有的同名非託管項目絕不覆寫，記為 `conflict`。apply 具冪等性並會清理多餘的託管產物；託管內容沒有變化時不重寫設定檔，未託管項目、註解與其他欄位原樣保留。
- **內建 MCP 服務** — 在「整理指南」中選擇要綁定 icydog MCP 的 Agent。手動修改過的同名項目會保留並顯示衝突。
- **CLI 能力一致** — 所有操作只在 `crates/core` 實作一次，桌面端、`icydog` CLI 與 MCP 工具共用同一份邏輯與檔案鎖。
- **外掛開關與設定還原** — 可在 Agent 抽屜中啟停支援的原生外掛。設定中的「還原所有設定」（Restore all configs）會將已分發的 Skill 保留為實體目錄，並移除託管的 MCP 項目。「解除安裝前清理」（Uninstall cleanup）會在原用戶端還原接管前的內容和外掛原本的啟用狀態，移除後來分發的設定。

## 支援的 Agent

| Agent | 全域 skill / MCP | 專案 skill / MCP | 原生外掛開關 |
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

**Codex 外掛** — 點選全域 Codex 節點，依名稱或 ID 搜尋帳號外掛與本機外掛。內建元件、執行環境工具、預設背景外掛與僅有快取的項目不計入。即使 Sound 由服務預設提供，也只有在 Codex 確認已安裝時才會顯示。

- 帳號外掛的啟用狀態在 icydog 中僅供檢視。請在 Codex 中切換狀態、安裝或移除外掛。
- 本機開關會立即寫入使用者設定中既有的 `plugins."名稱@市集".enabled`。必要時開啟新對話或重新啟動 Codex。專案或工作區原則可能覆寫設定。

開啟節點或重試時，icydog 會向 Codex 查詢已安裝的外掛。若查詢失敗，仍可管理本機開關。數量未知表示無法確認帳號清單。請依提示檢查 CLI、登入狀態或網路，再重新讀取外掛。

icydog 只讀取 Codex 使用者層級設定檔 `$CODEX_HOME/config.toml`（預設為 `~/.codex/config.toml`）來判斷專案是否受信任。該目錄對應的 `[projects."<path>"]` 下必須有 `trust_level = "trusted"`。icydog 不會自動將專案設為受信任。對於受信任的專案，icydog 會將 skill 連結放在專案內的 `.agents/skills/`，將 MCP 項目寫入 `.codex/config.toml`。

專案節點的 `projectClients` 列出可用的用戶端。沒有可用的用戶端時，專案會保留綁定並顯示 `pending`。以 Claude Code 或 Kimi Code 開啟該目錄，或在 Codex 中信任該專案後，按一下 **Apply**（套用）。如果某個用戶端的專案記錄無法讀取或解析，icydog 會保留該用戶端現有的託管連結和 MCP 項目。

全域 Agent 會自動偵測。各用戶端的完整路徑與格式見 [docs/development.md](docs/development.md)。

## 安裝

[下載 Windows 或 macOS 版 icydog](https://icydog.wylong.uno/#download)。v0.1.1 是更名後首次重新編譯的版本，使用獨立的 `~/.icydog` 資料目錄，不會自動移轉舊版設定。

| 平台 | 架構 | 安裝檔 |
| --- | --- | --- |
| Windows | x64 | [`icydog_0.1.10_x64-setup.exe`](https://icydog-downloads.wylong.uno/download/v0.1.10/icydog_0.1.10_x64-setup.exe) |
| macOS | Universal（Apple Silicon + Intel） | [`icydog_0.1.10_universal.dmg`](https://icydog-downloads.wylong.uno/download/v0.1.10/icydog_0.1.10_universal.dmg) |

SHA-256 校驗碼：[`SHA256SUMS.txt`](https://icydog-downloads.wylong.uno/download/v0.1.10/SHA256SUMS.txt)。

舊版使用者需先手動安裝 v0.1.8。之後，桌面版會在啟動時檢查正式版更新，也可在「設定 → 一般」手動檢查。儲存工作並關閉已連線的 Agent 後，選擇「安裝並重新啟動」。應用程式會驗證更新檔及其簽章中的版本號。

> Windows 安裝檔尚無 Authenticode 簽章，macOS 版尚無 Developer ID 簽章與公證。手動下載後請先核對 SHA-256 校驗碼。

Windows 需要 [WebView2](https://developer.microsoft.com/microsoft-edge/webview2/)（Windows 11 與較新的 Windows 10 已內建）。

### 從原始碼建置

前置：Rust stable（Windows 用 MSVC，macOS 用 Xcode Command Line Tools）、Node.js 20+、pnpm 10+。

```bash
# 桌面端開發
cd apps/desktop
pnpm install
pnpm tauri dev

# 建置正式安裝檔
pnpm tauri build
```

提交前請執行測試與型別檢查：

```bash
cargo test --workspace
cd apps/desktop && pnpm build
```

## 快速開始

桌面版會依照目前的系統顯示視窗控制項、快速鍵和路徑範例。下文以 `~` 表示使用者的個人目錄。

| 系統 | 預設設定中心 | 檔案管理工具 | 命令列 |
| --- | --- | --- | --- |
| Windows | `%USERPROFILE%\.icydog` | 檔案總管 | PowerShell |
| macOS | `~/.icydog` | Finder | 終端機 |

1. **綁定 Agent**。開啟「整理指南」，在目標全域 Agent 旁按「綁定」。首次綁定或升級後，完全結束並重新開啟該用戶端。
2. **複製整理指令**，貼到已綁定的 Agent 對話中並送出。「請呼叫 icydog 的 `refresh` 工具，整理所有偵測到的本機全域 Agent 的 Skill 與 MCP，列出新增項目和衝突。」畫布會自動更新。「套用」僅同步現有綁定。
3. **加入套件**：右鍵畫布可匯入本機目錄、GitHub 倉庫或啟動命令；內容統一存到 `~/.icydog/store/`。
4. **連接設定**。匯入 MCP 時會自動建立同名設定。Skill 套件需要先建立設定。從設定節點拖曳至全域 Agent 或專案即可繫結。

在 Windows 上再次啟動同一設定中心會顯示原有視窗。尚未匯入套件時，可在引導頁選擇 Agent 查看外掛程式。新增節點時會避開原有節點，盡量保留手動調整的位置。

未繫結或已停用全部設定的 Agent 屬於正常狀態。更新 MCP 前會檢查已繫結的目標。若專案暫時無法存取或偵測到手動修改的同名項目，請先還原目錄或處理衝突，再更新套件。若套件目錄已被占用，請改用其他名稱匯入。

Codex 會檢查 `~/.agents/skills/` 和 `$CODEX_HOME/skills/`（預設 `~/.codex/skills/`）。共用 Skill 會在原位置建立連結。內建項目、隱藏目錄、連結及兩個目錄中的同名衝突會略過。

在 Windows 安裝完成頁勾選啟動選項後按「完成」即可開啟 icydog。匯入、更新與整理使用的輔助命令在背景執行。「更新套件」會取得最新內容並同步到已繫結的 Agent，僅適用於儲存庫與可存取的獨立本機來源目錄。「診斷」只會檢查。按「重新套用並複查」才會同步已啟用的設定並顯示剩餘問題。

整理會修正節點重疊和連線反向的版面，也可按「重新排列節點」恢復三欄。停用 MCP 設定會保留繫結並移除用戶端檔案中的受管項目。已開啟的用戶端若仍顯示舊工具，請重新連接 MCP 或重新啟動用戶端。整理會略過 Codex 桌面版內建的 `node_repl`，只將可確認由舊版自動接管、未經修改且僅供 Codex 使用的項目交還 Codex。

## 解除安裝 icydog

請先結束所有 Agent。v0.1.3 在設定中新增 **Uninstall cleanup**。如果自訂了 `ICYDOG_HOME` 或用戶端目錄，請在相同環境下執行清理。

- **Windows** — 在系統「設定 → 應用程式 → 已安裝的應用程式」中解除安裝 icydog。確認後，解除安裝程式會先清理設定，再移除應用程式。就地更新或重新安裝會略過清理。
- **macOS** — 在 icydog 中開啟 **Settings → Uninstall cleanup → Review uninstall cleanup**，選擇 **Clean up and quit**。等應用程式結束後，在 Finder 的「應用程式」中將 `icydog.app` 移到垃圾桶。直接拖到垃圾桶會略過清理。

清理會將Agent 整理時接管的 Skill 與 MCP 項目還原到原本的全域用戶端，清空綁定，並移除全域及專案中的託管 Skill 連結、MCP 項目（含 icydog 自身註冊）和帶標記的 Git 排除規則。

從 v0.1.3 起，清理時會將透過 icydog 啟用或停用過的原生外掛還原為首次切換前的狀態。已移除或已還原的外掛會略過，清理不會刪除外掛。

清理 DeepSeek Harness 時，icydog 會逐一核對各份設定檔。若同名服務的設定不同，或某份設定檔缺少該項目，整理時會保留原設定，不接管該服務。

**解除安裝後若要繼續使用透過 icydog 新增的 Skill 與 MCP，請在各用戶端自行設定。**

清理後，設定中心的 `uninstalled-<時間戳記>/` 備份不會自動載入。如要再次使用，請開啟「整理指南」重新綁定 Agent 並設定。

舊版可能缺少接管紀錄，僅能還原可確認來源的內容。如有同名衝突或寫入失敗，請先排除問題並重試清理，再移除應用程式。

從 `icedog` 升級時，icydog 會檢查殘留的 `icedog` 和 `icydog-icedog` 自動註冊項目。僅清理符合舊版註冊內容且執行檔已不存在的項目。同名的自訂項目會保留。

## 運作原理

```mermaid
flowchart LR
  subgraph Store[中央 store]
    P[套件快照]
  end
  subgraph Routing[原子路由]
    C[設定]
  end
  P -->|select| C
  C -->|apply| A[全域 Agent]
  C -->|apply| J[專案 Agent]
```

- **狀態**：`~/.icydog/state.toml` 儲存套件、設定、Agent 與綁定關係；`~/.icydog/ui-layout.json` 只儲存畫布位置。
- **內容**：`~/.icydog/store/<package>/` 每個套件只儲存一份快照。skill 以連結寫入目標；MCP 渲染成各用戶端原生格式。
- **託管邊界**：skill 連結必須指向 store；MCP 中 `icydog-` 前綴的 key（以及保留的 `icydog` 自身項目）歸 icydog 管理，其餘使用者內容原樣保留。
- 在 **設定 → 一般 → 設定中心** 查看建置類型、實際路徑與目錄來源。正式版預設使用 `~/.icydog`，開發版預設使用 `~/.icydog-dev`。可用 `ICYDOG_HOME` 覆寫狀態目錄。開發版會隔離全域寫入，除非設定了 `ICYDOG_ALLOW_REAL_TARGETS=1`。專案仍寫入所選目錄。
- **衝突與錯誤**：既有的同名非託管 skill 或 MCP 項目會回報 `conflict` 且永不覆寫。apply 出錯時 state 已儲存不回滾，錯誤會顯示在介面與 `apply_errors` 中，並記錄到 `~/.icydog/logs/`。

## CLI 與 MCP

桌面端與 CLI 共用同一套核心邏輯與狀態目錄：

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

`icydog mcp` 可啟動 stdio 服務。只有已綁定、啟用且用戶端項目相符的全域 Agent 才能呼叫 `refresh`。CLI 不再提供直接整理指令。

## 文件

- [官網](https://icydog.wylong.uno)
- [開發文件](docs/development.md)：架構、磁碟配置、寫入規則、用戶端轉接器以及完整 CLI / MCP 參考
- [AGENTS.md](AGENTS.md)：貢獻者與 Coding Agent 的約定
- [發布套件](https://icydog.wylong.uno/#download)：Windows 與 macOS 預先建置安裝檔

## 參與貢獻

請從工作分支向 `dev` 提交 PR。僅限本倉庫的 `dev` 向 `main` 提交發版 PR。提交前請閱讀[貢獻與 CI 指南](CONTRIBUTING.md)。

歡迎提交 Issue 與 Pull Request。業務邏輯請統一放在 `crates/core`，確保 CLI、桌面端與 MCP 服務行為一致；行為變更請在 `crates/core/tests/flow.rs` 補整合測試，並在提交前執行 `cargo test --workspace` 與 `pnpm build`。

## 授權條款

icydog 採用 [Apache License 2.0](LICENSE) 授權。

<div align="center">
  <sub>Built with Rust, Tauri, and Vue. <a href="https://icydog.wylong.uno">icydog.wylong.uno</a></sub>
</div>
