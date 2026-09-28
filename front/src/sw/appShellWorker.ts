/**
 * platform/work-offline — the service worker of the web build: it keeps
 * the built app (HTML, scripts, styles, fonts) so the app starts without
 * network. Data never goes through it: `/api/*` (REST, GraphQL, the
 * WebSockets), CalDAV/CardDAV and anything off-origin reach the network
 * untouched and are never stored.
 *
 * Updates wait for the page: a new build installs next to the running
 * one and only takes over when the page posts `SKIP_WAITING` (the
 * "new version" prompt), never mid-session on its own.
 *
 * `appShellWorker` runs inside the worker. The build serialises it with
 * `serviceWorkerSource` (see vite.config.ts), so it must stay
 * self-contained: no imports, no references outside its body.
 */

/** The slice of the Cache API this file uses (typed here: the build
 *  config that imports this file has no DOM library). */
interface ShellCache {
  addAll(requests: Request[]): Promise<void>
  match(request: Request | string, options?: { ignoreVary?: boolean }): Promise<Response | undefined>
}
interface ShellCacheStorage {
  open(name: string): Promise<ShellCache>
  keys(): Promise<string[]>
  delete(name: string): Promise<boolean>
}

/** The slice of the worker global this file uses (tests pass a fake). */
interface ShellWorkerScope {
  location: { origin: string }
  caches: ShellCacheStorage
  clients: { claim(): Promise<void> }
  skipWaiting(): Promise<void>
  fetch(request: Request): Promise<Response>
  addEventListener(type: string, listener: (event: never) => void): void
}

interface ExtendableEventLike {
  waitUntil(p: Promise<unknown>): void
}
interface FetchEventLike {
  request: Request
  respondWith(r: Promise<Response>): void
}
interface MessageEventLike {
  data: unknown
}

function appShellWorker(sw: ShellWorkerScope, version: string, precache: string[]): void {
  const prefix = 'devotion-shell-'
  const cacheName = prefix + version
  const shellPage = '/index.html'

  /** Only the app's own static files: same origin, GET, outside the
   *  server routes. */
  function isShellRequest(request: Request): boolean {
    if (request.method !== 'GET') return false
    const url = new URL(request.url)
    if (url.origin !== sw.location.origin) return false
    const path = url.pathname
    if (path === '/api' || path.startsWith('/api/')) return false
    if (path === '/dav' || path.startsWith('/dav/')) return false
    if (path.startsWith('/.well-known/')) return false
    if ((request.headers.get('upgrade') ?? '').toLowerCase() === 'websocket') return false
    return true
  }

  async function fromShell(request: Request): Promise<Response> {
    const cache = await sw.caches.open(cacheName)
    // Every app route (/page/…, /share/…) is the same single page: the
    // copy kept with this version, so a reload never mixes versions.
    // `ignoreVary`: a server answering `Vary: Origin` would otherwise
    // never match the module scripts (sent with an Origin header) to the
    // copies precached without one, and the app would start blank.
    const hit =
      request.mode === 'navigate'
        ? await cache.match(shellPage)
        : await cache.match(request, { ignoreVary: true })
    return hit ?? sw.fetch(request)
  }

  sw.addEventListener('install', (event: ExtendableEventLike) => {
    event.waitUntil(
      sw.caches
        .open(cacheName)
        // `reload`: fetch past the HTTP cache, never keep a stale copy.
        .then((cache) =>
          cache.addAll(
            precache.map(
              (url) => new Request(new URL(url, sw.location.origin).href, { cache: 'reload' }),
            ),
          ),
        ),
    )
  })

  sw.addEventListener('activate', (event: ExtendableEventLike) => {
    event.waitUntil(
      sw.caches
        .keys()
        .then((keys) =>
          Promise.all(
            keys
              .filter((key) => key.startsWith(prefix) && key !== cacheName)
              .map((key) => sw.caches.delete(key)),
          ),
        )
        .then(() => sw.clients.claim()),
    )
  })

  sw.addEventListener('message', (event: MessageEventLike) => {
    const data = event.data as { type?: string } | null
    if (data?.type === 'SKIP_WAITING') void sw.skipWaiting()
  })

  sw.addEventListener('fetch', (event: FetchEventLike) => {
    if (!isShellRequest(event.request)) return
    event.respondWith(fromShell(event.request))
  })
}

/** The worker file the build emits: `appShellWorker` bound to this
 *  build's version and file list. */
export function serviceWorkerSource(version: string, precache: string[]): string {
  return (
    `// Devotion app shell, version ${version}. Generated at build time.\n` +
    `(${appShellWorker.toString()})(self, ${JSON.stringify(version)}, ${JSON.stringify(precache)});\n`
  )
}
