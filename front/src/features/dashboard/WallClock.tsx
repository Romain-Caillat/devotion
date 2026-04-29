import { useEffect, useState } from 'react'
import { format } from 'date-fns'
import { fr } from 'date-fns/locale'

// **Review patch P3** — locale-explicit French formatting so the time
// matches the date below (which is hard-coded `fr` via date-fns).
// Devotion's UI is uniformly French (CLAUDE.md communication rule);
// prior `Intl.DateTimeFormat(undefined, ...)` would render time in the
// runtime locale and date in French, mixing two locales on one
// surface. Blind Hunter finding B10.
const HHMM = new Intl.DateTimeFormat('fr', {
  hour: '2-digit',
  minute: '2-digit',
  hour12: false,
})

const FULL = new Intl.DateTimeFormat('fr', {
  hour: '2-digit',
  minute: '2-digit',
  weekday: 'long',
  day: 'numeric',
  month: 'long',
  hour12: false,
})

/**
 * Story 3.6 — live clock + localised date for the wall display.
 *
 * Updates exactly once per minute aligned to the next minute boundary:
 * a single `setTimeout` fires at `(60 - now.getSeconds()) * 1000 -
 * now.getMilliseconds()` ms after mount, then a `setInterval(60_000)`
 * keeps the cadence aligned. Per-second ticks would re-render 59x for
 * no visual change (display is `HH:mm`, not `HH:mm:ss`).
 *
 * `tabular-nums` keeps each digit slot at the same width so the
 * `12:00 → 12:01` transition does not visually wobble.
 */
export function WallClock() {
  const [now, setNow] = useState(() => new Date())

  useEffect(() => {
    // **Review patch P2** — recursive `setTimeout` (not `setInterval`)
    // so each tick re-aligns to the next minute boundary. Browser
    // throttling (background tab → 1 Hz cap or full freeze), system
    // sleep, NTP correction, and DST transitions all drift a fixed
    // `setInterval(tick, 60_000)` away from the true minute boundary —
    // for an always-on kiosk display, the clock would visibly lag
    // after a single tab-occlusion. Re-scheduling each iteration
    // recovers the alignment automatically. Edge Case Hunter findings
    // #2, #3, Blind Hunter #B7.
    let timeoutId: ReturnType<typeof setTimeout> | null = null
    const scheduleNext = () => {
      const now = new Date()
      const msToNextMinute =
        (60 - now.getSeconds()) * 1000 - now.getMilliseconds()
      timeoutId = setTimeout(() => {
        setNow(new Date())
        scheduleNext()
      }, msToNextMinute)
    }
    scheduleNext()
    return () => {
      if (timeoutId) clearTimeout(timeoutId)
    }
  }, [])

  const hhmm = HHMM.format(now)
  const dateStr = format(now, 'EEEE d MMMM', { locale: fr })

  return (
    <div
      role="timer"
      aria-label={FULL.format(now)}
      className="flex flex-col items-center py-6 md:py-8"
    >
      <span className="text-5xl font-bold tabular-nums">{hhmm}</span>
      <span className="text-base text-muted-foreground capitalize">
        {dateStr}
      </span>
    </div>
  )
}
