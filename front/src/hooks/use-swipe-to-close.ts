import { useCallback, useRef, type TouchEvent } from 'react'

/** Distance (px) a finger must travel before the gesture picks an axis. */
const SLOP_PX = 8
/** Pulled at least this far down, the sheet closes on release. */
const CLOSE_DISTANCE_PX = 80
/** …or this fraction of its own height, whichever is smaller. */
const CLOSE_FRACTION = 0.25
/** A quick flick closes it too, once past this minimum distance. */
const FLICK_VELOCITY_PX_PER_MS = 0.5
const FLICK_MIN_DISTANCE_PX = 30

interface Gesture {
  el: HTMLElement
  startX: number
  startY: number
  startTime: number
  /** Still a candidate: the sheet was scrolled to its top when touched. */
  tracking: boolean
  /** The gesture was recognised as a downward pull and moves the sheet. */
  dragging: boolean
  dy: number
}

export interface SwipeToCloseHandlers {
  onTouchStart: (e: TouchEvent<HTMLElement>) => void
  onTouchMove: (e: TouchEvent<HTMLElement>) => void
  onTouchEnd: (e: TouchEvent<HTMLElement>) => void
  onTouchCancel: (e: TouchEvent<HTMLElement>) => void
}

/**
 * `platform/adapt-mobile-layout` — pull a bottom sheet down to close it.
 *
 * The sheet follows the finger while it is pulled down and closes on
 * release past a threshold (or on a quick flick); otherwise it springs
 * back. The gesture only starts when the sheet is scrolled to its top
 * and the finger moves mostly downward, so scrolling a long list inside
 * the sheet, or swiping a horizontal picker, is left alone.
 *
 * Touch events rather than pointer events: the browser cancels the
 * pointer stream (`pointercancel`) as soon as it starts panning a
 * scrollable popup, which would end the gesture mid-pull.
 *
 * `close` is null (or `enabled` false) where the gesture does not apply
 * — on desktop, or for a popup that is not a sheet — and the handlers
 * are then inert.
 */
export function useSwipeToClose(
  close: (() => void) | null,
  enabled: boolean,
): SwipeToCloseHandlers {
  const gesture = useRef<Gesture | null>(null)

  const reset = (el: HTMLElement, animate: boolean) => {
    el.style.transition = animate ? 'translate 150ms ease-out' : ''
    el.style.translate = ''
  }

  const onTouchStart = useCallback(
    (e: TouchEvent<HTMLElement>) => {
      if (!enabled || !close || e.touches.length !== 1) {
        gesture.current = null
        return
      }
      const el = e.currentTarget
      const touch = e.touches[0]
      gesture.current = {
        el,
        startX: touch.clientX,
        startY: touch.clientY,
        startTime: Date.now(),
        tracking: !scrolledBetween(e.target as Node, el),
        dragging: false,
        dy: 0,
      }
    },
    [close, enabled],
  )

  const onTouchMove = useCallback((e: TouchEvent<HTMLElement>) => {
    const g = gesture.current
    if (!g || !g.tracking) return
    const touch = e.touches[0]
    if (!touch) return
    const dx = touch.clientX - g.startX
    const dy = touch.clientY - g.startY
    if (!g.dragging) {
      if (Math.abs(dx) < SLOP_PX && Math.abs(dy) < SLOP_PX) return
      if (dy > 0 && dy > Math.abs(dx)) {
        g.dragging = true
      } else {
        // Upward or sideways: a scroll or a horizontal swipe, not ours.
        g.tracking = false
        return
      }
    }
    g.dy = Math.max(0, dy)
    // `translate`, not `transform`: the popup's exit animation drives
    // `transform`, and the two compose, so a released sheet fades out
    // where the finger left it instead of jumping back up first.
    g.el.style.transition = 'none'
    g.el.style.translate = `0 ${g.dy}px`
  }, [])

  const finish = useCallback(
    (cancelled: boolean) => {
      const g = gesture.current
      gesture.current = null
      if (!g || !g.dragging) return
      const height = g.el.getBoundingClientRect().height
      const threshold =
        height > 0 ? Math.min(CLOSE_DISTANCE_PX, height * CLOSE_FRACTION) : CLOSE_DISTANCE_PX
      const elapsed = Math.max(1, Date.now() - g.startTime)
      const flick =
        g.dy >= FLICK_MIN_DISTANCE_PX && g.dy / elapsed >= FLICK_VELOCITY_PX_PER_MS
      if (!cancelled && close && (g.dy >= threshold || flick)) {
        // The popup unmounts on close; clear the offset anyway in case a
        // consumer keeps it mounted, so it reopens in place.
        const el = g.el
        close()
        window.setTimeout(() => reset(el, false), 300)
      } else {
        reset(g.el, true)
      }
    },
    [close],
  )

  const onTouchEnd = useCallback(() => finish(false), [finish])
  const onTouchCancel = useCallback(() => finish(true), [finish])

  return { onTouchStart, onTouchMove, onTouchEnd, onTouchCancel }
}

/**
 * True when the sheet, or any scrollable element between the touched
 * node and the sheet, is scrolled away from its top: pulling down there
 * scrolls that list back up rather than closing the sheet.
 */
function scrolledBetween(target: Node | null, sheet: HTMLElement): boolean {
  let node: Node | null = target
  while (node) {
    if (node instanceof HTMLElement && node.scrollTop > 0) return true
    if (node === sheet) return false
    node = node.parentNode
  }
  return sheet.scrollTop > 0
}

/** Runs `ours` then the caller's own handler, if any. */
export function composeTouch<E>(
  ours: (e: E) => void,
  theirs: ((e: E) => void) | undefined,
): (e: E) => void {
  return (e) => {
    ours(e)
    theirs?.(e)
  }
}
