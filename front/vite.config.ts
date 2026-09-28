import { defineConfig, type Plugin } from 'vite'
import react from '@vitejs/plugin-react'
import tailwindcss from '@tailwindcss/vite'
import path from 'path'
import { execSync } from 'node:child_process'
import { existsSync, readFileSync, readdirSync } from 'node:fs'
import { createHash } from 'node:crypto'
import { serviceWorkerSource } from './src/sw/appShellWorker'

// platform/report-ui-feedback — debug reports name the build they came
// from. Vite exposes VITE_* variables of the environment it starts in.
try {
  process.env.VITE_APP_COMMIT ??= execSync('git rev-parse --short HEAD', {
    stdio: ['ignore', 'pipe', 'ignore'],
  })
    .toString()
    .trim()
} catch {
  // Not a git checkout (e.g. a source tarball): no commit in reports.
}
process.env.VITE_APP_VERSION ??= JSON.parse(
  readFileSync(path.resolve(__dirname, 'package.json'), 'utf8'),
).version

/**
 * platform/work-offline — emits `sw.js`, the app shell service worker
 * (src/sw/appShellWorker.ts), listing every file of this build to keep
 * for an offline start: hashed chunks and styles (lazy routes and the
 * language catalogs included), index.html and the public files. Its
 * version is the commit plus a digest of the file list and index.html,
 * so any rebuild that changes the app is a new worker (a Docker build
 * has no git checkout: the digest alone then tells versions apart).
 */
function appShellServiceWorker(): Plugin {
  let publicDir = ''
  return {
    name: 'devotion-app-shell-sw',
    apply: 'build',
    configResolved(config) {
      publicDir = config.publicDir
    },
    generateBundle(_options, bundle) {
      const built = Object.keys(bundle).filter((f) => !f.endsWith('.map') && f !== 'sw.js')
      const publicFiles = publicDir && existsSync(publicDir) ? readdirSync(publicDir) : []
      const files = [...new Set([...built, ...publicFiles, 'index.html'])].sort()
      const html = bundle['index.html']
      const digest = createHash('sha256')
        .update(files.join('\n'))
        .update(html && html.type === 'asset' ? String(html.source) : '')
        .digest('hex')
        .slice(0, 12)
      const version = [process.env.VITE_APP_COMMIT, digest].filter(Boolean).join('-')
      const precache = ['/', ...files.map((f) => `/${f}`)]
      this.emitFile({
        type: 'asset',
        fileName: 'sw.js',
        source: serviceWorkerSource(version, precache),
      })
    },
  }
}

export default defineConfig({
  plugins: [react(), tailwindcss(), appShellServiceWorker()],
  resolve: {
    alias: {
      '@': path.resolve(__dirname, './src'),
    },
  },
  server: {
    port: 3334,
    strictPort: true,
    proxy: {
      // HTTP + WebSocket proxy — ws: true forwards upgrade requests to the
      // backend so /api/collab/{id} (y-websocket) and /api/graphql/ws
      // (GraphQL subscriptions) work in dev.
      '/api': {
        target: 'http://localhost:3333',
        changeOrigin: true,
        ws: true,
      },
      // calendar-server/serve-caldav — calendar apps talk to the CalDAV
      // routes, which live outside /api (RFC 6764 discovery included).
      '/dav': { target: 'http://localhost:3333', changeOrigin: true },
      '/.well-known/caldav': { target: 'http://localhost:3333', changeOrigin: true },
      '/.well-known/carddav': { target: 'http://localhost:3333', changeOrigin: true },
    },
  },
})
