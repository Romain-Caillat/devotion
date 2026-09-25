import { useSyncExternalStore } from 'react'

/**
 * Phone breakpoint. Mirrors Tailwind's `md` (768px): below it the app
 * switches to the mobile shell (bottom navigation, drawer sidebar,
 * card lists instead of tables).
 */
export const MOBILE_QUERY = '(max-width: 767px)'

function mediaQuery(): MediaQueryList | null {
  // jsdom and some embedded webviews ship without `matchMedia`; they get
  // the desktop layout rather than a crash.
  if (typeof window === 'undefined' || typeof window.matchMedia !== 'function') {
    return null
  }
  return window.matchMedia(MOBILE_QUERY)
}

function subscribe(onChange: () => void): () => void {
  const mql = mediaQuery()
  if (!mql) return () => {}
  mql.addEventListener('change', onChange)
  return () => mql.removeEventListener('change', onChange)
}

function getSnapshot(): boolean {
  return mediaQuery()?.matches ?? false
}

function getServerSnapshot(): boolean {
  return false
}

/**
 * True when the viewport is phone-sized. Read synchronously on the first
 * render (no effect round-trip), so a phone never paints the desktop
 * layout — with its fixed-width sidebar — for one frame.
 */
export function useIsMobile(): boolean {
  return useSyncExternalStore(subscribe, getSnapshot, getServerSnapshot)
}
