import { useCallback, useEffect, useRef } from 'react'

/**
 * platform/adapt-mobile-layout — run `task` one at a time.
 *
 * A call while a run is in flight does not start a second one, nor
 * cancel the first: it queues exactly one more run for when the current
 * one settles, however many calls arrive meanwhile. A steady stream of
 * calls therefore still lets every run finish, and the last call is
 * always followed by a run that started after it.
 */
export function useSingleFlight(task: () => Promise<unknown>): () => void {
  const latest = useRef(task)
  const running = useRef(false)
  const queued = useRef(false)

  useEffect(() => {
    latest.current = task
  }, [task])

  return useCallback(() => {
    const go = () => {
      if (running.current) {
        queued.current = true
        return
      }
      running.current = true
      void latest
        .current()
        .catch(() => {})
        .finally(() => {
          running.current = false
          if (queued.current) {
            queued.current = false
            go()
          }
        })
    }
    go()
  }, [])
}
