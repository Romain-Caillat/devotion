/**
 * platform/report-ui-feedback — the page says which build it is, so a
 * debug report names the exact code it was made on (`context.appVersion`,
 * `context.commit`). Two `<meta>` tags in index.html, read by
 * `src/lib/buildInfo.ts`:
 *
 *   <meta name="devotion-version" content="0.1.0">
 *   <meta name="devotion-commit" content="<full git SHA>">
 *
 * The commit comes from `DEVOTION_COMMIT` when set (the Docker build: its
 * context has no `.git`, so deploy/prod-deploy.sh passes it as a build
 * argument), else from `git rev-parse HEAD`, else it is left out. The dev
 * server recomputes it on every page load, so a report made after a
 * commit and a reload names that commit, not the one the server started
 * on.
 */
import { execSync } from 'node:child_process'
import { readFileSync } from 'node:fs'
import path from 'node:path'
import type { Plugin } from 'vite'

const SHA = /^[0-9a-f]{7,40}$/

/** `DEVOTION_COMMIT`, else the checkout's HEAD, else nothing. */
export function currentCommit(cwd: string, env: NodeJS.ProcessEnv = process.env): string | undefined {
  const given = env.DEVOTION_COMMIT?.trim().toLowerCase()
  if (given) return SHA.test(given) ? given : undefined
  try {
    const head = execSync('git rev-parse HEAD', { cwd, stdio: ['ignore', 'pipe', 'ignore'] })
      .toString()
      .trim()
    return SHA.test(head) ? head : undefined
  } catch {
    return undefined // not a git checkout (e.g. a source tarball)
  }
}

export function appVersion(root: string): string {
  return JSON.parse(readFileSync(path.join(root, 'package.json'), 'utf8')).version
}

export function buildInfo(root: string): Plugin {
  return {
    name: 'devotion:build-info',
    transformIndexHtml() {
      const commit = currentCommit(root)
      return [
        { tag: 'meta', attrs: { name: 'devotion-version', content: appVersion(root) }, injectTo: 'head' },
        ...(commit ? [{ tag: 'meta', attrs: { name: 'devotion-commit', content: commit }, injectTo: 'head' as const }] : []),
      ]
    },
  }
}
