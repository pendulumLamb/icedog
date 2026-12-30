<div align="center">
  <img src="docs/assets/logo.webp" alt="icydog logo" width="112" />
  <h1>icydog</h1>
  <p><strong>ローカル Coding Agent の Skill と MCP をまとめて管理するコントロールセンター。</strong></p>
  <p>コンテンツは中央ストアに一度だけインストールし、「パッケージ → 設定 → Agent」の三層で配布。<br/>13 種類の Coding Agent をビジュアルキャンバスから一元管理できます。</p>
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
  <a href="./README.md">English</a> · <a href="./README.zh-CN.md">简体中文</a> · <a href="./README.zh-TW.md">繁體中文</a> · <strong>日本語</strong>
</p>

<p align="center">
  <a href="https://icydog.wylong.uno"><strong>Website</strong></a> ·
  <a href="#インストール"><strong>ダウンロード</strong></a> ·
  <a href="docs/development.md"><strong>ドキュメント</strong></a>
</p>

![icydog デスクトップアプリ](docs/assets/app.webp)

## なぜ icydog なのか

Coding Agent はそれぞれ独自のディレクトリとファイル形式で skill や MCP サーバーを管理しています。同じ skill や MCP を 5 つのクライアントに重複インストールすると、ディスクを無駄に消費し、内容がずれ、アンインストール時には壊れたリンクや設定の残骸が残ります。

icydog は各パッケージの内容を中央ストアに 1 つだけ保存し、それ以外をすべて投影として扱います。

```text
パッケージ（内容スナップショット） ──▶ 設定（原子的スイッチ） ──▶ Agent（グローバル / プロジェクト）
```

skill はディレクトリリンクで配布し、MCP は各クライアントのネイティブ設定形式にマージします。icydog が変更するのは自身が管理するエントリだけです。

## 機能

- **単一パッケージストア** — ローカルフォルダ、git / GitHub リポジトリ、または `npx -y tavily-mcp` のような起動コマンドから skill（`SKILL.md`）と MCP（`mcp.toml`）をインポート。複数 skill のリポジトリは 1 パッケージにまとめ、リモートは最新の安定 tag を採用し、再インポートはインプレース更新します。
- **原子的な設定** — 1 つの設定は 1 つのパッケージにのみ対応し、有効 / 無効を切り替えられ、複数の Agent にバインドできます。skill 設定では個別 skill を ON/OFF でき、MCP パッケージにはパッケージ名と同じ単一の設定があります。
- **ビジュアルコントロールプレーン** — Tauri v2 + Vue 3 のデスクトップアプリがパッケージ、設定、Agent をノードグラフで表示。ノードのハンドルからドラッグしてバインドし、サイドパネルで状態を確認でき、apply 後の成果物の変化をその場で確認できます。外部で `state.toml` が変更されるとキャンバスが自動更新されます。
- **13 の Agent に対応** — Claude Code、Kimi Code、Codex、Gemini CLI、Grok Build、OpenCode、Hermes Agent、Pi、MiniMax Code、DeepSeek Harness、Antigravity、Oh My Pi、ZCode。JSON、JSONC、TOML、YAML、DeepSeek Harness profile の各ネイティブ形式で書き込みます。
- **既存設定の引き継ぎ** — 接続した Agent に `refresh` を依頼すると検出済みのグローバル Agent をすべて調べ、既存のグローバル skill と MCP エントリをパッケージ / 設定として取り込みます。skill は `.skill-lock.json`、GitHub リポジトリの内容、または共通の名前プレフィックスで分類し、MCP は npm / PyPI のメタデータから元リポジトリを特定します。Git のメタデータ、リンク、読み取れない項目を含む skill は元の場所に残ります。
- **プロジェクト単位の Agent** — 設定のバインドはプロジェクトごとに一度で済みます。Claude Code と Kimi Code では各クライアントで開いたことのあるフォルダーに、Codex ではユーザーが明示的に信頼したプロジェクトに設定を適用します。
- **管理対象だけを変更** — 同名の未管理エントリは決して上書きせず、`conflict` として報告します。apply は冪等で、古い管理対象成果物を削除し、変更がない場合は設定ファイルを書き換えません。未管理のエントリやコメント、その他のフィールドはそのまま保持されます。
- **組み込み MCP サーバー** — 「Agent guide」で選択した Agent にだけ icydog MCP を登録します。手動で変更された同名の設定は保持し、競合を表示します。
- **CLI と同等の機能** — すべての操作は `crates/core` に一度だけ実装され、デスクトップアプリ、`icydog` CLI、MCP サーバーが同じロジックとファイルロックを共有します。
- **プラグインの切り替えと設定の復元** — Agent ドロワーで対応するプラグインを切り替えられます。設定の **Restore all configs** は配布済みのスキルを実ディレクトリとして残し、管理対象の MCP エントリを削除します。**Uninstall cleanup** は取り込み前の設定とプラグインの有効・無効の状態を元のクライアントに復元し、後から配布した設定を削除します。

## 対応 Agent

| Agent | グローバル skill / MCP | プロジェクト skill / MCP | ネイティブプラグイン切替 |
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

**Codex プラグイン** — グローバルの Codex ノードを開くと、アカウントとローカルのプラグインを名前や ID で検索できます。組み込み機能、ランタイム、既定のバックグラウンド機能、キャッシュだけの項目は除外します。Sound は既定で配布される場合でも、Codex がインストール済みと確認したときだけ表示します。

- アカウントのプラグインは icydog で有効・無効の状態を確認できます。状態の変更やインストール、削除は Codex で行ってください。
- ローカルのスイッチを切り替えると、ユーザー設定の既存の `plugins."名前@マーケットプレイス".enabled` にすぐに保存されます。必要に応じて新しいチャットを開始するか Codex を再起動してください。プロジェクトやワークスペースのポリシーが優先される場合があります。

ノードを開くときと再試行時に、Codex にインストール済みのプラグインを問い合わせます。取得に失敗してもローカルの設定は変更できます。件数が不明な場合は、表示された案内に従って CLI、ログイン状態、ネットワークを確認し、一覧を再読み込みしてください。

Codex の信頼状態はユーザー設定ファイル `$CODEX_HOME/config.toml`（既定は `~/.codex/config.toml`）だけで判定します。該当する `[projects."<path>"]` セクションに `trust_level = "trusted"` が必要です。icydog がプロジェクトを自動で信頼することはありません。信頼済みのプロジェクトでは、`.agents/skills/` に skill のリンクを作成し、`.codex/config.toml` に MCP エントリを書き込みます。

プロジェクトノードの `projectClients` には適用可能なクライアントが表示されます。該当するクライアントがない場合もバインドは保持され、状態は `pending` になります。Claude Code または Kimi Code でフォルダーを開くか、Codex でプロジェクトを信頼してから「Apply」（適用）をクリックしてください。プロジェクトの記録を読み取れない場合や解析できない場合は、そのクライアントの管理対象リンクと MCP エントリを保持します。

グローバル Agent は自動検出されます。各クライアントのパスと形式の詳細は [docs/development.md](docs/development.md) を参照してください。

## インストール

[Windows 版または macOS 版の icydog をダウンロード](https://icydog.wylong.uno/en#download)。v0.1.1 は名称変更後に初めてビルドしたバージョンです。データは `~/.icydog` に保存され、旧版の設定は自動移行されません。

| プラットフォーム | アーキテクチャ | インストーラー |
| --- | --- | --- |
| Windows | x64 | [`icydog_0.1.10_x64-setup.exe`](https://icydog-downloads.wylong.uno/download/v0.1.10/icydog_0.1.10_x64-setup.exe) |
| macOS | Universal（Apple Silicon + Intel） | [`icydog_0.1.10_universal.dmg`](https://icydog-downloads.wylong.uno/download/v0.1.10/icydog_0.1.10_universal.dmg) |

SHA-256 チェックサム：[`SHA256SUMS.txt`](https://icydog-downloads.wylong.uno/download/v0.1.10/SHA256SUMS.txt)。

旧バージョンからは一度 v0.1.8 を手動でインストールしてください。以後は起動時または設定画面で安定版の更新を確認できます。作業を保存し、接続中の Agent を終了してからインストールと再起動を選択してください。アプリが更新ファイルと署名に含まれるバージョンを検証します。

> Windows 版は Authenticode 署名なし、macOS 版は Developer ID 署名と公証なしで配布しています。手動でダウンロードした場合は SHA-256 を確認してください。

Windows では [WebView2](https://developer.microsoft.com/microsoft-edge/webview2/) が必要です（Windows 11 と最新の Windows 10 には同梱）。

### ソースからビルド

必要なもの：Rust stable（Windows は MSVC、macOS は Xcode Command Line Tools）、Node.js 20 以上、pnpm 10 以上。

```bash
# デスクトップ開発
cd apps/desktop
pnpm install
pnpm tauri dev

# リリース用インストーラーをビルド
pnpm tauri build
```

コントリビュート前にテストと型チェックを実行してください。

```bash
cargo test --workspace
cd apps/desktop && pnpm build
```

## クイックスタート

デスクトップ版では OS に応じてウインドウ操作、ショートカット、パスの例が変わります。以下では `~` がホームディレクトリを表します。

| OS | 既定の設定ディレクトリ | ファイル管理 | コマンドライン |
| --- | --- | --- | --- |
| Windows | `%USERPROFILE%\.icydog` | エクスプローラー | PowerShell |
| macOS | `~/.icydog` | Finder | ターミナル |

1. **Agent を接続**。「Agent guide」で対象のグローバル Agent の「Connect」を選びます。初回の接続後やアップグレード後は、クライアントを完全に終了して開き直してください。
2. **「Copy prompt」で指示をコピー**し、接続した Agent に送信します。「icydog の `refresh` を使って、検出したすべてのグローバル Agent のスキルと MCP を整理し、追加項目と競合を報告してください」。グラフは自動で更新されます。「Apply」は既存の接続を同期します。
3. **パッケージを追加** — キャンバスを右クリックしてローカルフォルダ、GitHub リポジトリ、または起動コマンドをインポート。内容は `~/.icydog/store/` に一括保存されます。
4. **設定を接続する**。MCP をインポートすると同名の設定が自動で作成されます。スキルの場合は先に設定を作成してください。設定ノードからグローバル Agent またはプロジェクトにドラッグして接続します。

Windows では同じ設定ディレクトリで再度起動すると、既存のウィンドウが前面に表示されます。インポート前でも初期画面で Agent を選んでプラグインを確認できます。新しいノードは既存のノードを避けて配置し、手動で調整した位置をできるだけ維持します。

設定が未接続またはすべて無効な Agent は正常です。MCP の更新前に接続先を確認します。プロジェクトにアクセスできない場合や同名の項目が手動で変更されている場合は、問題を解消してから更新を再試行してください。パッケージのディレクトリが使用中の場合は別の名前を指定してください。

Codex は `~/.agents/skills/` と `$CODEX_HOME/skills/`（既定は `~/.codex/skills/`）を調べ、元の場所にリンクを作成します。組み込み項目、隠しディレクトリ、リンク、両方にある同名項目は除外します。

Windows のインストール完了画面で起動オプションを選択して「完了」を押すと icydog が開きます。インポートや更新に使うコマンドはバックグラウンドで動作します。「Update package」はリポジトリや独立したローカルフォルダーから最新の内容を取得し、連携中の Agent に同期します。「Diagnose」は確認のみ行います。「Reapply and recheck」を押すと、有効な設定を同期して残った問題を表示します。

整理時にノードの重なりや逆向きの接続を修正します。「Arrange nodes」で 3 列に戻せます。MCP 設定を無効にすると、バインドを保持してクライアントの設定ファイルから管理対象の項目を削除します。古いツールが残る場合は MCP を再接続するかクライアントを再起動してください。整理時には Codex デスクトップ版に付属の `node_repl` を取り込みません。旧版で自動的に取り込まれたことを確認でき、未変更で Codex のみに紐付いた項目は Codex に戻します。

## icydog のアンインストール

先にすべての Agent を終了してください。v0.1.3 で設定に **Uninstall cleanup** が追加されました。`ICYDOG_HOME` やクライアントのディレクトリを変更している場合は、同じ環境でクリーンアップを実行してください。

- **Windows** — Windows の「設定 → アプリ → インストールされているアプリ」から icydog をアンインストールします。確認後、設定のクリーンアップが完了するとアプリが削除されます。上書き更新や再インストールではクリーンアップをスキップします。
- **macOS** — icydog で **Settings → Uninstall cleanup → Review uninstall cleanup** を開き、**Clean up and quit** を選択します。アプリが終了したら、Finder の「アプリケーション」から `icydog.app` をゴミ箱に移してください。ゴミ箱に移すだけではクリーンアップは実行されません。

クリーンアップでは、整理時に取り込んだスキルと MCP エントリを元のクライアントのグローバル設定に戻し、バインドを解除します。各クライアントとプロジェクトから管理対象のスキルリンク、MCP エントリ（icydog 自身の登録を含む）、マーカー付きの Git 除外ルールを削除します。

icydog v0.1.3 以降で有効・無効を変更したネイティブプラグインは、最初の変更前の状態に戻ります。すでに削除されているものや元の状態に戻っているものはスキップします。プラグイン自体は削除しません。

DeepSeek Harness のクリーンアップでは各プロファイルを個別に確認します。同名サーバーの設定が異なる場合や、一部に登録がない場合、整理時にそのサーバーを管理対象に加えず、元の設定を残します。

**icydog で追加したスキルや MCP サーバーをアンインストール後も使う場合は、各クライアントで手動設定してください。**

クリーンアップ後の `uninstalled-<タイムスタンプ>/` バックアップは自動で読み込まれません。「Agent guide」で Agent を再接続し、設定し直してください。

旧バージョンでは取り込み時の記録が不足している場合があり、元の場所を特定できた項目のみ復元できます。名前の競合や書き込みエラーが発生した場合は、問題を解決してからクリーンアップを再試行してください。

`icedog` からの移行時には、旧版が登録した `icedog` と `icydog-icedog` のエントリを確認します。旧版の登録内容と一致し、実行ファイルが存在しない場合に限り削除します。同名のカスタム設定は保持されます。

## 仕組み

```mermaid
flowchart LR
  subgraph Store[中央ストア]
    P[パッケージスナップショット]
  end
  subgraph Routing[原子的ルーティング]
    C[設定]
  end
  P -->|select| C
  C -->|apply| A[グローバル Agent]
  C -->|apply| J[プロジェクト Agent]
```

- **状態**：`~/.icydog/state.toml` がパッケージ、設定、Agent、バインドを保存。`~/.icydog/ui-layout.json` はキャンバス上の位置のみを保存します。
- **内容**：`~/.icydog/store/<package>/` にパッケージごとに 1 つのスナップショット。skill はターゲットへリンクされ、MCP は各クライアントのネイティブ形式に変換されます。
- **管理範囲**：skill のリンクはストアを指すものだけが管理対象。MCP では `icydog-` 接頭辞のキー（および予約済みの `icydog` 自身のエントリ）が icydog の管理対象で、それ以外のユーザーコンテンツはそのまま保持されます。
- **Settings → General → Configuration center** でビルドの種類、使用中のパス、設定元を確認できます。既定の保存先はリリース版が `~/.icydog`、開発版が `~/.icydog-dev` です。`ICYDOG_HOME` で変更できます。開発版は `ICYDOG_ALLOW_REAL_TARGETS=1` を設定しない限りグローバル設定への書き込みを隔離します。プロジェクト設定は選択したディレクトリに書き込まれます。
- **競合とエラー**：同名の未管理 skill または MCP エントリは `conflict` として報告され、決して上書きされません。apply でエラーが発生しても state は保存されたままで、エラーは UI と `apply_errors` に表示され、`~/.icydog/logs/` に記録されます。

## CLI と MCP

デスクトップアプリと CLI は同じコアロジックと状態ディレクトリを共有します。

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

`icydog mcp` は stdio サーバーを起動します。`refresh` は接続が有効で登録内容が一致するグローバル Agent からのみ呼び出せます。CLI から直接整理するコマンドはありません。

## ドキュメント

- [Website](https://icydog.wylong.uno)
- [開発ガイド](docs/development.md) — アーキテクチャ、ディスクレイアウト、書き込みルール、クライアントアダプター、CLI / MCP リファレンス
- [AGENTS.md](AGENTS.md) — コントリビューターと Coding Agent 向けの規約
- [リリース](https://icydog.wylong.uno/en#download) — Windows と macOS のビルド済みインストーラー

## コントリビュート

作業ブランチから `dev` へプルリクエストを送ってください。`main` へのリリース PR はこのリポジトリの `dev` からのみ受け付けます。提出前に[コントリビューションと CI のガイド](CONTRIBUTING.md)をご確認ください。

Issue と Pull Request を歓迎します。CLI、デスクトップアプリ、MCP サーバーの挙動を揃えるため、ビジネスロジックは `crates/core` に集約してください。挙動を変更する場合は `crates/core/tests/flow.rs` に統合テストを追加し、提出前に `cargo test --workspace` と `pnpm build` を実行してください。

## ライセンス

icydog は [Apache License 2.0](LICENSE) の下で提供されています。

<div align="center">
  <sub>Built with Rust, Tauri, and Vue. <a href="https://icydog.wylong.uno">icydog.wylong.uno</a></sub>
</div>
