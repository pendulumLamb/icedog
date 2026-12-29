import test from 'node:test'
import assert from 'node:assert/strict'
import { selectScope } from './ci-scope.mjs'

test('only known low-cost changes on dev take the shorter path', () => {
  const check = (...files) => selectScope('pull_request', 'dev', files)
  assert.equal(check('docs/guide.md', 'README.zh-CN.md'), 'docs')
  assert.equal(check('docs/assets/app.webp', 'apps/desktop/src/App.vue'), 'frontend')
  assert.equal(selectScope('push', 'dev', ['apps/desktop/tests/layout.test.mjs']), 'frontend')
  for (const p of ['Cargo.lock', 'apps/desktop/src-tauri/src/lib.rs', 'apps/desktop/pnpm-lock.yaml',
    '.github/workflows/ci.yml', 'unknown', 'crates/core/src/lib.rs', 'README.md.exe']) {
    assert.equal(check('docs/guide.md', 'apps/desktop/src/App.vue', p), 'full')
  }
})

test('missing history, releases, weekly runs and dispatches always require the full matrix', () => {
  assert.equal(selectScope('pull_request', 'dev', []), 'full')
  for (const event of ['push', 'pull_request', 'schedule', 'workflow_dispatch']) {
    assert.equal(selectScope(event, 'main', ['README.md']), 'full')
  }
  for (const event of ['schedule', 'workflow_dispatch', 'workflow_call']) {
    assert.equal(selectScope(event, 'dev', ['README.md']), 'full')
  }
})
