/**
 * access/enforce-encryption-tiers — the installed app's own address,
 * `devotion://open/<kind>/<id>` (src-tauri/src/app_link.rs).
 *
 * In the browser, "Ouvrir dans l'application" on a YubiKey field fires
 * this link for the page on screen. In the app, a link the system hands
 * over is validated by the Rust side, then pulled here and passed to the
 * router: it only ever opens a page. Nothing is shown, unlocked or
 * written, and sign-in and permissions apply as for any navigation. Any
 * web page can fire the link, so the path is checked again here with
 * the same rule.
 */
import { useEffect, useRef } from 'react'
import { useNavigate } from 'react-router'
import { tauriInvoke } from './tauri'

const SCHEME = 'devotion'

/** Dispatched by the Rust side when a link is waiting (no payload). */
export const APP_LINK_EVENT = 'devotion:app-link'

/** The router's page kinds a link may open (App.tsx). */
const ROUTE = /^\/(page|database|dashboard|view)\/([0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12})$/i

/** `/page/<uuid>` (id lowercased) when `path` is exactly a page route,
 *  null for anything else. */
export function appRouteOf(path: string): string | null {
  const match = ROUTE.exec(path)
  return match ? `/${match[1]}/${match[2].toLowerCase()}` : null
}

/** The app address of the page at `pathname`, or null when that page
 *  cannot be opened by a link (settings, a shared link, the home…). */
export function appLinkFor(pathname: string): string | null {
  const route = appRouteOf(pathname)
  return route ? `${SCHEME}://open${route}` : null
}

/** Hand `href` to the system, which opens the app when it is installed
 *  (the browser may ask first). Without the app nothing happens, or the
 *  browser says it cannot open the address. */
export function openAppLink(href: string): void {
  window.location.href = href
}

/**
 * Installed app: open the page a `devotion://` link asked for, at start
 * (the link that launched the app) and whenever another one arrives.
 * Does nothing in a browser. Mounted once, inside the router.
 */
function useAppLinkNavigation(): void {
  const navigate = useNavigate()
  const navigateRef = useRef(navigate)
  useEffect(() => {
    navigateRef.current = navigate
  }, [navigate])

  useEffect(() => {
    const invoke = tauriInvoke()
    if (!invoke) return
    const pull = () => {
      invoke<string | null>('app_link_take').then(
        (path) => {
          const route = typeof path === 'string' ? appRouteOf(path) : null
          if (route) navigateRef.current(route)
        },
        (err: unknown) => console.warn('[app-link] the page a link asked for was not read', err),
      )
    }
    window.addEventListener(APP_LINK_EVENT, pull)
    pull()
    return () => window.removeEventListener(APP_LINK_EVENT, pull)
  }, [])
}

/** Mount point for `useAppLinkNavigation` (renders nothing). */
export function AppLinkNavigation(): null {
  useAppLinkNavigation()
  return null
}
