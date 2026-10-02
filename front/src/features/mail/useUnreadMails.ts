import { useEffect, useState } from 'react'
import { MAILS_CHANGED_EVENT, unreadMailCount } from '@/lib/mail'

/** How often the sidebar asks again, besides a screen's own changes. */
const UNREAD_POLL_MS = 60_000

/**
 * capture/mark-mails-read — unread mails in the person's inboxes (the
 * sidebar badge): asked every minute, when the tab comes back, and
 * whenever the Mails screen marks a mail. `enabled: false` (mails not
 * available here) asks nothing.
 */
export function useUnreadMails(enabled: boolean): number {
  const [count, setCount] = useState(0)
  useEffect(() => {
    if (!enabled) return
    let cancelled = false
    const load = () => {
      unreadMailCount()
        .then((n) => {
          if (!cancelled) setCount(n)
        })
        .catch(() => {})
    }
    load()
    const timer = window.setInterval(load, UNREAD_POLL_MS)
    const onVisible = () => {
      if (document.visibilityState === 'visible') load()
    }
    window.addEventListener(MAILS_CHANGED_EVENT, load)
    document.addEventListener('visibilitychange', onVisible)
    return () => {
      cancelled = true
      window.clearInterval(timer)
      window.removeEventListener(MAILS_CHANGED_EVENT, load)
      document.removeEventListener('visibilitychange', onVisible)
    }
  }, [enabled])
  return enabled ? count : 0
}
