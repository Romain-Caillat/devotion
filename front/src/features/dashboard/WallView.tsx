import { useLayoutEffect } from 'react'
import { DashboardView } from './DashboardView'
import { WallClock } from './WallClock'

/**
 * Story 3.6 — chromeless wall display surface.
 *
 * Mounted at `/wall/:id` as a SIBLING of the catch-all `/*` route in
 * `<App>` (NOT nested under `<Layout>`), so `<Sidebar>` /
 * `<SearchPalette>` / Cmd+/+K key handlers never mount in wall mode.
 * This is a structural promise of "no chrome", not a per-component
 * conditional.
 *
 * The `<html>` `wall` class toggle is the ONE viable lever for global
 * Tailwind rem scaling — `index.css`'s `html.wall { font-size: 24px }`
 * inflates every Tailwind rem-based utility (text, padding, gap,
 * min-h, etc.) so the wall display reaches NFR23 readability + UX
 * spec line 320's 66 px touch targets without per-element overrides.
 * The cleanup callback removes the class so the editing UI never
 * inherits the 1.5x scale when the user navigates away.
 *
 * Auto-refresh on data change is fully inherited from Stories 3.2
 * (per-dashboard `useBlockChangeSubscription`) and 3.3 (per-source
 * widget body subscriptions). Wall mode does not touch the
 * subscription pipe.
 */
export function WallView({ readOnly = false }: { readOnly?: boolean } = {}) {
  // **Review patch P1** — `useLayoutEffect` (not `useEffect`) so the
  // `wall` class is on `<html>` BEFORE the first browser paint. Without
  // this, the kiosk visibly flashes from 16 px to 24 px on every mount
  // (FOUW). Edge Case Hunter finding #7.
  useLayoutEffect(() => {
    document.documentElement.classList.add('wall')
    return () => {
      document.documentElement.classList.remove('wall')
    }
  }, [])
  return (
    <div className="flex h-screen flex-col bg-background text-foreground">
      <WallClock />
      <DashboardView wallMode readOnly={readOnly} />
    </div>
  )
}
