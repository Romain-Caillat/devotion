import {
  useRef,
  useState,
  type KeyboardEvent,
  type MouseEvent,
  type PointerEvent,
} from 'react'
import { useTranslation } from 'react-i18next'
import type { Block } from '@/lib/types'
import { EntryMenu } from './EntryMenu'
import type { EntryActions } from './useEntryActions'

/**
 * Story 2.8 — Single bar on the Timeline view, representing one entry
 * positioned at its date-axis property value.
 *
 * Owns its own pointer state to disambiguate click vs drag intent via
 * a 5-px movement threshold (matches `@dnd-kit` PointerSensor's
 * `activationConstraint` used by KanbanView at `KanbanView.tsx:227`):
 * below the threshold, releasing fires `onClick`; past the threshold,
 * the bar enters drag mode and `onDragStart`/`onDrag`/`onDragEnd` fire.
 *
 * Drag state lives in REFS (not React state) so pointer handlers read
 * the synchronous source of truth — React's batched state updates can
 * leave `pointerUp` reading stale `isDragging` on some mobile
 * touch-to-pointer paths. Refs sidestep that race; a tiny `tick`
 * counter triggers re-renders for the CSS transform/cursor only.
 *
 * Native `click` event is suppressed via a `didDragRef` guard on the
 * button's `onClick` handler — `e.preventDefault()` on `pointerup`
 * does NOT reliably suppress click in all browsers (especially when
 * `setPointerCapture` re-routes events).
 */

const DRAG_THRESHOLD_PX = 5

interface TimelineBarProps {
  entryId: string
  title: string
  /** Human-readable, locale-aware date label for `aria-label`. */
  dateLabel: string
  /** Width of the bar in CSS px (computed from zoom × tick width). */
  barWidthPx: number
  /** True while a drag PATCH is in flight (visual-busy state). */
  isOptimistic?: boolean
  onClick: () => void
  onDragStart: (clientX: number) => void
  onDrag: (deltaX: number) => void
  onDragEnd: (deltaX: number) => void
  onDragCancel: () => void
  /** `platform/unify-item-menus` — the entry menu (right-click,
   *  Shift+F10). The drag starts on the primary button only, so a
   *  right-click never moves the bar. None when omitted, and none
   *  while the bar's move is still being saved. */
  entry?: Block
  actions?: EntryActions
}

export function TimelineBar({
  entryId,
  title,
  dateLabel,
  barWidthPx,
  isOptimistic = false,
  onClick,
  entry,
  actions,
  onDragStart,
  onDrag,
  onDragEnd,
  onDragCancel,
}: TimelineBarProps) {
  const { t } = useTranslation(['databaseLayouts', 'common'])
  // Refs are the source of truth for pointer handlers — they're read
  // synchronously inside event listeners where React's batched state
  // updates would leave us with a stale `isDragging` value. State is
  // mirrored from the refs and drives the render output (the CSS
  // transform / cursor switch); refs are never read during render
  // (per react-hooks/refs lint).
  const isDraggingRef = useRef(false)
  const deltaXRef = useRef(0)
  const startXRef = useRef<number | null>(null)
  // Armed between pointerdown and the first pointermove past threshold.
  const armedRef = useRef(false)
  // Set true once a pointermove crosses threshold; consumed by the
  // button's `onClick` to suppress the synthetic click that some
  // browsers emit after a drag-ending pointerup. Cleared on the next
  // pointerdown so the next gesture's click is allowed.
  const didDragRef = useRef(false)
  // Render-only mirror of the drag state — handlers update refs
  // (synchronous source of truth) AND state (re-render trigger).
  const [renderState, setRenderState] = useState({ isDragging: false, deltaX: 0 })

  const syncRenderState = () => {
    setRenderState({
      isDragging: isDraggingRef.current,
      deltaX: deltaXRef.current,
    })
  }

  const reset = () => {
    isDraggingRef.current = false
    deltaXRef.current = 0
    startXRef.current = null
    armedRef.current = false
    syncRenderState()
  }

  const handlePointerDown = (e: PointerEvent<HTMLButtonElement>) => {
    if (e.button !== 0) return // primary pointer only
    // Clear the post-drag click guard at the start of every gesture so
    // a fresh click is not mis-attributed to the previous drag.
    didDragRef.current = false
    // JSDOM ships no pointer-capture API; guard so unit tests don't blow up.
    if (typeof e.currentTarget.setPointerCapture === 'function') {
      e.currentTarget.setPointerCapture(e.pointerId)
    }
    startXRef.current = e.clientX
    armedRef.current = true
  }

  const handlePointerMove = (e: PointerEvent<HTMLButtonElement>) => {
    if (!armedRef.current || startXRef.current == null) return
    const dx = e.clientX - startXRef.current
    if (!isDraggingRef.current) {
      if (Math.abs(dx) >= DRAG_THRESHOLD_PX) {
        isDraggingRef.current = true
        didDragRef.current = true
        onDragStart(startXRef.current)
        onDrag(dx)
        deltaXRef.current = dx
        syncRenderState()
      }
    } else {
      onDrag(dx)
      deltaXRef.current = dx
      syncRenderState()
    }
  }

  const handlePointerUp = (e: PointerEvent<HTMLButtonElement>) => {
    if (
      typeof e.currentTarget.hasPointerCapture === 'function' &&
      e.currentTarget.hasPointerCapture(e.pointerId)
    ) {
      e.currentTarget.releasePointerCapture(e.pointerId)
    }
    if (isDraggingRef.current) {
      onDragEnd(deltaXRef.current)
    }
    // For non-drag pointerup, the native `click` event fires next and
    // the button's `onClick` handler invokes the user-supplied
    // `onClick`. We don't fire it from here — that would risk
    // double-fire in browsers AND silently rely on a pointerup-only
    // pathway in tests. Tests should pair `pointerUp` with `click`.
    reset()
  }

  const handlePointerCancel = (e: PointerEvent<HTMLButtonElement>) => {
    if (
      typeof e.currentTarget.hasPointerCapture === 'function' &&
      e.currentTarget.hasPointerCapture(e.pointerId)
    ) {
      e.currentTarget.releasePointerCapture(e.pointerId)
    }
    if (isDraggingRef.current) {
      onDragCancel()
    }
    reset()
  }

  const handleKeyDown = (e: KeyboardEvent<HTMLButtonElement>) => {
    if (e.key === 'Escape' && isDraggingRef.current) {
      e.preventDefault()
      onDragCancel()
      reset()
      return
    }
    // Enter / Space activate the bar (keyboard equivalent of click).
    if ((e.key === 'Enter' || e.key === ' ') && !isDraggingRef.current) {
      e.preventDefault()
      onClick()
    }
  }

  // Native click handler — suppressed when the gesture ended in a
  // drag (didDragRef set in pointerMove past threshold). Relying on
  // `e.preventDefault()` in pointerup is unreliable across browsers.
  const handleClick = (e: MouseEvent<HTMLButtonElement>) => {
    if (didDragRef.current) {
      e.preventDefault()
      e.stopPropagation()
      didDragRef.current = false
      return
    }
    onClick()
  }

  // Render reads the mirrored state, NOT the refs — refs are
  // forbidden during render (react-hooks/refs lint). Handlers update
  // both atomically via `syncRenderState`.
  const { isDragging, deltaX } = renderState

  const bar = (
    <button
      type="button"
      data-entry-id={entryId}
      aria-label={t('timeline.barLabel', { title, date: dateLabel })}
      aria-busy={isOptimistic}
      onClick={handleClick}
      onPointerDown={handlePointerDown}
      onPointerMove={handlePointerMove}
      onPointerUp={handlePointerUp}
      onPointerCancel={handlePointerCancel}
      onKeyDown={handleKeyDown}
      style={{
        width: `${barWidthPx}px`,
        transform: isDragging ? `translate3d(${deltaX}px, 0, 0)` : undefined,
        touchAction: 'none',
      }}
      className={`flex h-7 items-center overflow-hidden rounded-md border border-primary/30 bg-primary/15 px-2 text-xs font-medium text-primary transition-colors duration-100 hover:bg-primary/25 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring ${
        isDragging ? 'cursor-grabbing shadow-md' : 'cursor-grab'
      } ${isOptimistic ? 'opacity-60' : ''}`}
    >
      <span className="block w-full truncate text-left">{title}</span>
    </button>
  )
  if (!entry) return bar
  return (
    <EntryMenu
      entry={entry}
      {...actions}
      disabled={!actions || isOptimistic || entry.id.startsWith('tmp-')}
      render={bar}
    />
  )
}
