import { useEffect, useState } from 'react'
import { useTranslation } from 'react-i18next'
import { formatDate, formatDateTime, formatTime } from '@/lib/format'

// **Review patch P3** — time and date share one locale: the language on
// screen, through `lib/format` (never the runtime locale, which could
// mix two languages on one surface — Blind Hunter finding B10).
const HHMM: Intl.DateTimeFormatOptions = { hour: '2-digit', minute: '2-digit', hour12: false }

const DAY: Intl.DateTimeFormatOptions = { weekday: 'long', day: 'numeric', month: 'long' }

const FULL: Intl.DateTimeFormatOptions = { ...HHMM, ...DAY }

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
  // Re-render on a language change: the formatters read it at call time.
  useTranslation()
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

  const hhmm = formatTime(now, HHMM)
  const dateStr = formatDate(now, DAY)

  return (
    <div
      role="timer"
      aria-label={formatDateTime(now, FULL)}
      className="flex flex-col items-center py-6 md:py-8"
    >
      <span className="text-5xl font-bold tabular-nums">{hhmm}</span>
      <span className="text-base text-muted-foreground capitalize">
        {dateStr}
      </span>
    </div>
  )
}
