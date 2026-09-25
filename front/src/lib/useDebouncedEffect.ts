import { useEffect, useRef } from 'react'

interface DebouncedEffectOptions {
  /**
   * Run the pending callback immediately when the component unmounts
   * instead of dropping it. For persistence effects whose component can
   * be swapped out mid-debounce (switching database views remounts the
   * view): without it, an edit made less than `delay` ms before the
   * switch never reaches the server. The callback must therefore be
   * safe to run after unmount (no reliance on state setters landing).
   */
  flushOnUnmount?: boolean
}

/**
 * Run `effect` after `value` has stayed unchanged for `delay` ms.
 *
 * Intended for "persist on change, but don't flood the server while
 * the user is still adjusting a slider / typing a filter value" —
 * Story 2.4 uses this to debounce view-config PATCHes at 400ms.
 *
 * The effect receives no arguments; capture whatever you need from
 * the enclosing closure. Returns the React cleanup behaviour: if
 * `value` changes again before the timer fires, the pending callback
 * is cancelled.
 */
export function useDebouncedEffect(
  effect: () => void,
  deps: readonly unknown[],
  delay: number,
  options: DebouncedEffectOptions = {},
): void {
  const pending = useRef<(() => void) | null>(null)

  useEffect(() => {
    pending.current = effect
    const handle = setTimeout(() => {
      pending.current = null
      effect()
    }, delay)
    return () => clearTimeout(handle)
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [...deps, delay])

  const flushOnUnmount = options.flushOnUnmount ?? false
  useEffect(
    () => () => {
      if (!flushOnUnmount) return
      const run = pending.current
      pending.current = null
      run?.()
    },
    [flushOnUnmount],
  )
}
