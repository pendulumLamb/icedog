# CI and release operations

## Branch policy

The default branch is `dev`. The repository rules in [.github/rulesets](../.github/rulesets) must also be active on GitHub. Committing JSON alone does not activate them. Both rulesets disallow force pushes and deletion, require pull requests, resolved threads, an up-to-date base and three checks from GitHub Actions. There are no bypass actors.

Only a release PR from this repository's own `dev` may target `main`. The guard closes other PRs to `main` from a trusted default-branch workflow. It never checks out PR code. A scheduled sweep covers PRs with conflicts or fork runs awaiting approval. Required checks prevent merges even if the guard is delayed.

Use a merge commit to promote `dev` to `main`. Before the next promotion, merge the latest `main` into a topic branch off `dev` and land it through a checked PR into `dev`. This keeps the release branch in the history required by strict status checks.

## Verification

[CI](../.github/workflows/ci.yml) runs on PR submission, edits, updates and reopening. The read-only Anti Slop job does not check out PR code. It requires an explicit pass. The final gate checks job results even if a dependency failed or was skipped. Rust formatting is advisory until the existing formatting differences are resolved. Clippy errors, locked Rust tests and the desktop type check and build are required on Windows and macOS.

## Build and release

macOS jobs use Apple Silicon first. If the runner fails, select **Re-run failed jobs** to retry on Intel. Both builds produce a universal DMG. Before upload, the workflow checks the Windows installer metadata and mounts the DMG to verify the app identifier, version and both CPU architectures. A retry runs the same commit and keeps the same PR requirements.

1. Align the version in `Cargo.toml`, `apps/desktop/package.json` and `apps/desktop/src-tauri/tauri.conf.json`. Refresh the lockfile as needed and submit the change through `dev`.
2. For a rehearsal, run **Build installers and release** manually on `dev`. Download the `release-bundle` Actions artifact. This path never publishes a GitHub Release.
3. After a reviewed promotion to `main`, tag the current main commit with `vX.Y.Z` and push that single tag. The tag, main commit and package versions must match.
4. The [release workflow](../.github/workflows/build-installers.yml) runs CI again and builds Windows x64 NSIS and universal macOS DMG installers. It checks the filenames, computes SHA-256 checksums and stages the three files as a draft. Only the publication job can write release contents. It downloads the draft, compares checksums and publishes after verification.
5. If verification fails, inspect the draft and artifacts. Existing releases and drafts are never overwritten. Do not move a published tag. Use a new version for a correction.
6. The website mirrors pinned releases separately. Update `icydog-web` using its release instructions after publication. Installer signing requires platform signing credentials and is not configured here.
