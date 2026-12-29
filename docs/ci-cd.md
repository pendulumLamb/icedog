# CI and release operations

## Branch policy

The default branch is `dev`. The repository rules in [.github/rulesets](../.github/rulesets) must also be active on GitHub. Committing JSON alone does not activate them. Both rulesets disallow force pushes and deletion, require pull requests, resolved threads, an up-to-date base and three checks from GitHub Actions. There are no bypass actors.

Only a release PR from this repository's own `dev` may target `main`. [Route and label PRs](../.github/workflows/pr-metadata.yml) uses the default branch workflow when CI is requested for a pull request. It rechecks open PRs to `main` before closing invalid ones, and updates area labels for the matching PR to `dev`. Maintainers can also run a manual sweep. This job reads GitHub metadata only and never checks out PR code, artifacts or caches. It needs neither a schedule nor an exception to the public repository event policy. Required checks prevent merges even if the guard is delayed.

Use a merge commit to promote `dev` to `main`. Before the next promotion, merge the latest `main` into a topic branch off `dev` and land it through a checked PR into `dev`. This keeps the release branch in the history required by strict status checks.

## Verification

[CI](../.github/workflows/ci.yml) runs on PR submission, edits, updates and reopening. The read-only Anti Slop job does not check out PR code. It requires an explicit pass. The final gate checks job results even if a dependency failed or was skipped. Rust formatting is advisory until the existing formatting differences are resolved.

For PRs targeting `dev`, use the classifier from the trusted base commit. Changes confined to documentation and the PR template run policy, quality and scope checks. Desktop UI and test changes also run the TypeScript build and layout tests on Linux. Native code, dependencies, workflow changes, unrecognized paths or missing history require the complete Windows and macOS matrix. The same scope rules apply to pushes to `dev`. Releases, `main`, manual runs and the weekly run on Sunday at 19:41 UTC always run both systems. New commits cancel obsolete checks for the same PR.

## Build and release

macOS jobs use Apple Silicon first. If the runner fails, select **Re-run failed jobs** to retry on Intel. Both builds produce a universal DMG. Before upload, the workflow checks the Windows installer metadata and mounts the DMG to verify the app identifier, version and both CPU architectures. A retry runs the same commit and keeps the same PR requirements.

1. Align the version in `Cargo.toml`, `apps/desktop/package.json` and `apps/desktop/src-tauri/tauri.conf.json`. Refresh the lockfile as needed and submit the change through `dev`.
2. For a rehearsal, run **Build installers and release** manually on `dev`. Download the `release-bundle` Actions artifact. This path never publishes a GitHub Release.
3. After a reviewed promotion to `main`, tag the current main commit with `vX.Y.Z` and push that single tag. The tag, main commit and package versions must match.
4. The [release workflow](../.github/workflows/build-installers.yml) runs CI again and builds Windows x64 NSIS and universal macOS DMG installers. It validates both installers and writes their SHA-256 checksums. A separate signing job prepares the Windows installer and a universal app archive taken from the mounted DMG. The draft contains both installers, SHA256SUMS.txt, the app archive, two signatures and latest.json. Only the publication job can write release contents. It downloads the draft, compares checksums and publishes a prerelease after verification.
5. If verification fails, inspect the draft and artifacts. Existing releases and drafts are never overwritten. Do not move a published tag. Use a new version for a correction.
6. Install and verify the prerelease before promoting it in GitHub Releases. Clear the prerelease flag and make it the latest stable release. [Sync stable downloads](../.github/workflows/sync-downloads.yml) runs on this promotion and can also be run manually. It verifies the latest release, requests the public mirror manifest and compares each public file with the GitHub asset. Publishing an older release does not replace the latest downloads.
7. The website uses `https://icydog-downloads.wylong.uno/release.json` as its version source. The download Worker can mirror the verified assets into R2 when a bucket is bound. The public GitHub release remains the fallback. No Cloudflare write token is shared with the source repository.

## Desktop updater

Use a dedicated Tauri signing key. Put its public half in the updater configuration and the private half in the `TAURI_SIGNING_PRIVATE_KEY` environment secret in `icydog-updater`. Restrict environment deployments to version tags matching `v*`. Only the sign step receives that secret. Keep a separate encrypted key backup. Changing the public key without a transition release will break installed clients.

The sign job checks the npm package hashes against values pinned from the desktop pnpm lockfile before running the standalone Tauri CLI. Update both hashes and the CLI version together. The trusted signature comment must include the app version. A Windows x64 installer and a universal macOS archive serve all three platform keys. The app only installs after user confirmation, an exact stable URL check and successful signature verification. A manual upgrade to v0.1.8 is required for older versions.

## Optional Apple signing

To enable Developer ID signing and notarization, configure the repository secrets `APPLE_CERTIFICATE` (base64-encoded P12), `APPLE_CERTIFICATE_PASSWORD`, `APPLE_SIGNING_IDENTITY`, `APPLE_ID`, `APPLE_PASSWORD` (app-specific) and `APPLE_TEAM_ID`. Set the repository variable `ICYDOG_APPLE_SIGNING` to `enabled` only when these are configured. Missing values or failed verification then stop packaging. Without this setting the workflow preserves the current unsigned distribution. Test the first signed build with a manual rehearsal on the reviewed branch.
