# Contributing to icydog

Open a topic branch from `dev` and choose `dev` as the pull request base. Direct pushes to either protected branch are blocked. Only a release PR from this repository's own `dev` can target `main`. Other PRs targeting `main` may appear briefly before the guard closes them.

## Before opening a PR

1. Describe a reproducible problem or a concrete use case. Keep the change focused.
2. Read [AGENTS.md](AGENTS.md). Put shared behavior in `crates/core` and cover behavior changes in `crates/core/tests/flow.rs`. Keep tests isolated from real agent configuration.
3. Run `cargo clippy --workspace --all-targets --locked` and `cargo test --workspace --locked`. In `apps/desktop`, run `pnpm install --frozen-lockfile` and `pnpm build`. Report the commands and results you actually verified, including any platform you could not test.
4. Use the [PR template](.github/pull_request_template.md). Keep the three headings, fill in each section in English or Chinese, and check the verification box after reviewing the diff. You are responsible for generated code and claims about tests.

## How checks work

- **PR policy** checks the base and head branches.
- **Anti Slop** checks the description, template, diff size and file changes. Keep the PR within 80 files and 10,000 changed lines. Publish new installers through the [release process](docs/ci-cd.md). Do not add them to `releases/`. Contributor account age and profile details are not scored.
- **CI gate** requires the policy, Anti Slop and the checks selected by the [CI scope rules](docs/ci-cd.md#verification) to pass. All release PRs run Windows and macOS tests. Resolve review threads and keep your branch up to date with `dev`.

If a check fails, read the job summary and correct the PR description or push a fix. Both actions trigger another check. If a maintainer reopens a PR and Anti Slop reports a skipped result, update the description to run a fresh check.

## 中文说明

从 `dev` 新建工作分支，PR 的目标选 `dev`。只有本仓库的 `dev` 分支可以向 `main` 提交发版 PR。请保留模板的三个英文标题，可以用中文说明问题、实现方法、实际运行的测试和结果。审阅整个改动后再勾选确认框。自动检查未通过时可以修改说明或提交修复重新检查。请勿提交密钥、真实用户配置或新安装包。
