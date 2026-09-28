import { toast } from 'sonner'
import { i18n } from '@/i18n'

/**
 * platform/work-offline — registers the app shell service worker (see
 * `src/sw/appShellWorker.ts`) on the web build, so the app starts
 * without network. Not in the dev server (its modules are not a build),
 * not in the installed app (its files are already on the device).
 *
 * A new version never replaces the running one by itself: once it is
 * ready, a lasting prompt offers to reload, and only that click lets it
 * take over.
 */
export function shouldRegisterAppShell(
  prod: boolean = import.meta.env.PROD,
  win: Window = window,
): boolean {
  return prod && !('__TAURI_INTERNALS__' in win) && 'serviceWorker' in win.navigator
}

const UPDATE_TOAST_ID = 'app-update'
const UPDATE_CHECK_MS = 60 * 60 * 1000

export function registerAppShell(): void {
  if (!shouldRegisterAppShell()) return
  const container = navigator.serviceWorker
  let reloadAsked = false
  // The new version took over because the prompt asked it to: reload
  // onto it once. A first install claiming the page reloads nothing.
  container.addEventListener('controllerchange', () => {
    if (!reloadAsked) return
    reloadAsked = false
    window.location.reload()
  })

  const offer = (worker: ServiceWorker) => {
    toast(i18n.t('common:appUpdate.available'), {
      id: UPDATE_TOAST_ID,
      duration: Infinity,
      action: {
        label: i18n.t('common:appUpdate.reload'),
        onClick: () => {
          reloadAsked = true
          worker.postMessage({ type: 'SKIP_WAITING' })
        },
      },
    })
  }

  container
    .register('/sw.js', { scope: '/' })
    .then((registration) => {
      // Only an update of a page already served by a worker is offered;
      // the very first install has nothing to replace.
      if (registration.waiting && container.controller) offer(registration.waiting)
      registration.addEventListener('updatefound', () => {
        const installing = registration.installing
        installing?.addEventListener('statechange', () => {
          if (installing.state === 'installed' && container.controller) offer(installing)
        })
      })
      // Long-lived tabs look for a new version now and then, and when
      // the network comes back.
      setInterval(() => void registration.update().catch(() => {}), UPDATE_CHECK_MS)
      window.addEventListener('online', () => void registration.update().catch(() => {}))
    })
    .catch((err: unknown) => console.error('service worker registration failed', err))
}
