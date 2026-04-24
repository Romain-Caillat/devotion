import { useEffect } from 'react'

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
): void {
  useEffect(() => {
    const handle = setTimeout(effect, delay)
    return () => clearTimeout(handle)
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [...deps, delay])
}
