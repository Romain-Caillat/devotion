import {
  KeyboardSensor,
  MouseSensor,
  TouchSensor,
  useSensor,
  useSensors,
  type KeyboardCoordinateGetter,
} from '@dnd-kit/core'

/**
 * How long a finger must rest on a drag handle before the item lifts.
 * Shorter and a scroll gesture that starts on a handle picks the item
 * up; longer and the press feels unresponsive.
 */
export const LONG_PRESS_MS = 250

/**
 * `platform/adapt-mobile-layout` — drag sensors that work with a finger.
 *
 * A single `PointerSensor` with a distance threshold treats a touch
 * swipe as a drag, so scrolling a list on a phone grabs whatever row the
 * thumb landed on. Mouse and touch are split instead: the mouse still
 * starts dragging after 5px of movement, a finger has to press and hold
 * (long-press) and may wobble a few pixels while doing so.
 */
export function useDragSensors(options: { keyboard?: KeyboardCoordinateGetter | true } = {}) {
  const mouse = useSensor(MouseSensor, { activationConstraint: { distance: 5 } })
  const touch = useSensor(TouchSensor, {
    activationConstraint: { delay: LONG_PRESS_MS, tolerance: 5 },
  })
  const keyboard = useSensor(
    KeyboardSensor,
    typeof options.keyboard === 'function' ? { coordinateGetter: options.keyboard } : {},
  )
  // `useSensors` drops null entries: the keyboard sensor is registered
  // only when the caller asked for it.
  return useSensors(mouse, touch, options.keyboard ? keyboard : null)
}

/** Vertical position of the pointer or finger that started a drag. */
export function activatorClientY(event: Event): number {
  if (typeof TouchEvent !== 'undefined' && event instanceof TouchEvent) {
    const touch = event.touches[0] ?? event.changedTouches[0]
    return touch?.clientY ?? 0
  }
  return (event as MouseEvent).clientY
}
