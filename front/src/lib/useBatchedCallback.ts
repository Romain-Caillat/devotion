import { useCallback, useEffect, useRef } from 'react'

/**
 * platform/adapt-mobile-layout — collapse a burst of calls into one.
 *
 * The returned function schedules `callback` to run `wait` ms after the
 * last call of a burst, and at the latest `maxWait` ms after the burst's
 * first call, so a burst that never pauses (a large import streaming
 * thousands of new pages) still runs it now and then instead of never.
 * A pending run is dropped on unmount.
 */
export function useBatchedCallback(
  callback: () => void,
  wait: number,
  maxWait: number,
): () => void {
  const latest = useRef(callback)
  const timer = useRef<ReturnType<typeof setTimeout> | null>(null)
  const burstStart = useRef<number | null>(null)

  useEffect(() => {
    latest.current = callback
  }, [callback])

  useEffect(
    () => () => {
      if (timer.current !== null) clearTimeout(timer.current)
      timer.current = null
      burstStart.current = null
    },
    [],
  )

  return useCallback(() => {
    const now = Date.now()
    if (burstStart.current === null) burstStart.current = now
    const delay = Math.max(0, Math.min(wait, burstStart.current + maxWait - now))
    if (timer.current !== null) clearTimeout(timer.current)
    timer.current = setTimeout(() => {
      timer.current = null
      burstStart.current = null
      latest.current()
    }, delay)
  }, [wait, maxWait])
}
