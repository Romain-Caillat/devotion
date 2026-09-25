import { useEffect, useState } from 'react'

/**
 * Pixels of the layout viewport currently covered at the bottom by the
 * on-screen keyboard (0 when it is closed or the browser has no
 * `visualViewport`). A `position: fixed; bottom: 0` element lifted by
 * this amount sits right above the keyboard instead of behind it —
 * iOS Safari keeps fixed elements anchored to the layout viewport,
 * which the keyboard does not shrink.
 */
export function useKeyboardInset(enabled = true): number {
  const [inset, setInset] = useState(0)
  useEffect(() => {
    const vv = typeof window !== 'undefined' ? window.visualViewport : null
    if (!enabled || !vv) return
    const update = () => {
      setInset(Math.max(0, window.innerHeight - (vv.height + vv.offsetTop)))
    }
    update()
    vv.addEventListener('resize', update)
    vv.addEventListener('scroll', update)
    return () => {
      vv.removeEventListener('resize', update)
      vv.removeEventListener('scroll', update)
    }
  }, [enabled])
  return enabled ? inset : 0
}
