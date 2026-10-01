import { useEffect, useState } from 'react'
import { TASKS_CHANGED_EVENT, WAITING_POLL_MS, waitingTaskCount } from '@/lib/assistant'

/**
 * intelligence/work-in-my-space — how many of the person's tasks wait
 * for their answer (the sidebar badge). A validation waits without a
 * time limit, so the badge is all that recalls it: asked again every
 * `WAITING_POLL_MS`, when the tab comes back, and whenever a screen
 * changed a task. `enabled: false` (no signed-in person) asks nothing.
 */
export function useWaitingTasks(enabled: boolean): number {
  const [count, setCount] = useState(0)
  useEffect(() => {
    if (!enabled) return
    let cancelled = false
    const load = () => {
      waitingTaskCount()
        .then((n) => {
          if (!cancelled) setCount(n)
        })
        .catch(() => {})
    }
    load()
    const timer = window.setInterval(load, WAITING_POLL_MS)
    const onVisible = () => {
      if (document.visibilityState === 'visible') load()
    }
    window.addEventListener(TASKS_CHANGED_EVENT, load)
    document.addEventListener('visibilitychange', onVisible)
    return () => {
      cancelled = true
      window.clearInterval(timer)
      window.removeEventListener(TASKS_CHANGED_EVENT, load)
      document.removeEventListener('visibilitychange', onVisible)
    }
  }, [enabled])
  return enabled ? count : 0
}
