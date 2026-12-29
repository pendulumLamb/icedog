import { execFileSync } from 'node:child_process'
import { readFileSync } from 'node:fs'
import { pathToFileURL } from 'node:url'

// Only known docs and frontend paths can reduce a run. Changes to tooling,
// Rust, Tauri, workflows and the lockfiles always exercise both native builds.
export function selectScope(event, base, paths) {
  if (!['push', 'pull_request'].includes(event) || base !== 'dev' || !paths.length) return 'full'
  let scope = 'docs'
  for (const path of paths) {
    if (/^(?:docs\/|(?:README(?:\.[\w-]+)?|CONTRIBUTING|AGENTS)\.md$|\.github\/pull_request_template\.md$)/.test(path)) continue
    if (/^apps\/desktop\/(?:src\/|tests\/|public\/|(?:index|mock)\.html$)/.test(path)) {
      scope = 'frontend'
      continue
    }
    return 'full'
  }
  return scope
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const event = process.env.GITHUB_EVENT_NAME
  const payload = JSON.parse(readFileSync(process.env.GITHUB_EVENT_PATH, 'utf8'))
  const base = payload.pull_request?.base.ref ?? process.env.GITHUB_REF_NAME
  let paths = []
  if (base === 'dev' && (event === 'pull_request' || event === 'push')) {
    const start = payload.pull_request?.base.sha ?? payload.before
    const end = payload.pull_request?.head.sha ?? payload.after
    const sep = event === 'pull_request' ? '...' : '..'
    if ([start, end].every(sha => /^[a-f0-9]{40}$/.test(sha) && !/^0+$/.test(sha))) {
      try {
        // Include both sides of renames. Unavailable history forces full CI.
        const diff = execFileSync('git', ['diff', '--name-only', '--no-renames', '-z', start + sep + end, '--'])
        paths = diff.toString().split('\0').filter(Boolean)
      } catch {
        console.error('Could not resolve changes. Running full CI.')
      }
    }
  }
  console.log('scope=' + selectScope(event, base, paths))
}
