import { useCallback, useEffect, useLayoutEffect, useRef, useState } from 'react'

/**
 * Story 3.4 — fixed row height on the dashboard grid (in pixels). Used
 * by both the inline `style={{ gridAutoRows: ... }}` on
 * `<DashboardGrid>` AND the snap math in `snapDragDelta` so the visual
 * grid and the drag arithmetic agree on one row = `ROW_HEIGHT_PX`. The
 * 120 px target matches Story 3.3's `min-h-[120px]` body slot plus the
 * frame chrome (header + padding ≈ 76 px) so widget headers always have
 * room without clipping the body.
 */
export const ROW_HEIGHT_PX = 120

/**
 * Story 3.4 — the gap (in pixels) between grid cells in `md:` and up.
 * Tailwind v4 `md:gap-8` → 2rem (32 px) per
 * `https://tailwindcss.com/docs/gap`. Hard-coding here is a minor
 * coupling to the Tailwind class on `<DashboardGrid>` but lets the
 * snap math run pure (no DOM read for the gap).
 */
export const GRID_GAP_PX_MD = 32

/**
 * Story 3.4 — `xl:gap-4` shrinks the gap to 16 px on desktop. We read
 * the actual gap at runtime via `getComputedStyle` instead of guessing
 * by viewport so the snap math stays correct under both breakpoints.
 */
function readGapPx(el: HTMLElement): number {
  const cs = window.getComputedStyle(el)
  // `column-gap` is the canonical CSS property; Tailwind compiles to
  // either `gap` (shorthand) or per-axis. `parseFloat` of '32px' → 32.
  const raw = cs.columnGap || cs.getPropertyValue('column-gap') || '0px'
  const px = parseFloat(raw)
  return Number.isFinite(px) ? px : 0
}

interface GridGeometry {
  /** Width of one column in pixels (excluding the gap). */
  cellWidth: number
  /** Height of one row in pixels (matches `ROW_HEIGHT_PX`). */
  cellHeight: number
  /** Gap between cells in pixels. */
  gap: number
}

/**
 * Story 3.4 — measure the dashboard grid's cell dimensions.
 *
 * Reads the grid container's `getBoundingClientRect` and computes
 * `cellWidth = (rect.width - 11 * gap) / 12`. Recomputes on
 * `window.resize`. The hook returns sentinel values (`cellWidth = 0`)
 * before the first measurement, which the consumer (`<DashboardGrid>`)
 * can guard against in its `onDragEnd` handler.
 */
export function useGridGeometry(ref: React.RefObject<HTMLElement | null>): GridGeometry {
  const [geometry, setGeometry] = useState<GridGeometry>({
    cellWidth: 0,
    cellHeight: ROW_HEIGHT_PX,
    gap: 0,
  })

  const measure = useCallback(() => {
    const el = ref.current
    if (!el) return
    const rect = el.getBoundingClientRect()
    if (rect.width === 0) return
    const gap = readGapPx(el)
    // 12 columns separated by 11 gaps.
    const cellWidth = (rect.width - 11 * gap) / 12
    setGeometry((prev) => {
      if (
        Math.abs(prev.cellWidth - cellWidth) < 0.5 &&
        Math.abs(prev.gap - gap) < 0.5
      ) {
        return prev
      }
      return { cellWidth, cellHeight: ROW_HEIGHT_PX, gap }
    })
  }, [ref])

  useLayoutEffect(() => {
    measure()
  }, [measure])

  useEffect(() => {
    let raf = 0
    const onResize = () => {
      cancelAnimationFrame(raf)
      raf = requestAnimationFrame(measure)
    }
    window.addEventListener('resize', onResize, { passive: true })
    return () => {
      cancelAnimationFrame(raf)
      window.removeEventListener('resize', onResize)
    }
  }, [measure])

  return geometry
}

/**
 * Story 3.4 — pure snap-math helper.
 *
 * Converts a pointer delta (`dx`, `dy` in pixels, from dnd-kit's
 * `event.delta`) into a snapped widget geometry on the 12-col grid.
 * The function is pure so it is unit-testable without rendering
 * (AC7.4); the `<DashboardGrid>` `onDragEnd` handler calls it once on
 * release.
 *
 * `gestureType`:
 *   - `'move'` — translate `current.x` by `Math.round(dx / colPitch)`
 *     columns and `current.y` by `Math.round(dy / rowPitch)` rows.
 *     Geometry (`w`, `h`) is preserved. Output is clamped so the
 *     resulting widget stays inside the grid:
 *       `0 ≤ newX ≤ 12 - current.w * 3`
 *       `0 ≤ newY ≤ 12 - current.h`
 *   - `'resize'` — translate `current.w` by
 *     `Math.round(dx / (colPitch * 3))` `w`-units (1 unit = 3 columns)
 *     and `current.h` by `Math.round(dy / rowPitch)` rows. Position
 *     (`x`, `y`) is preserved. Output clamps `w` and `h` to `1..=4`
 *     and rejects sizes that would push the widget off-grid given
 *     `current.x` / `current.y`:
 *       `1 ≤ newW ≤ min(4, (12 - current.x) / 3)` (integer floor)
 *       `1 ≤ newH ≤ min(4, 12 - current.y)`
 *
 * Sentinel: when `geometry.cellWidth` is 0 (not measured yet), returns
 * `current` unchanged so a drag fired before the first layout effect
 * does not commit garbage geometry.
 */
export function snapDragDelta(
  delta: { x: number; y: number },
  geometry: GridGeometry,
  current: { x: number; y: number; w: number; h: number },
  gestureType: 'move' | 'resize',
): { x: number; y: number; w: number; h: number } {
  if (geometry.cellWidth <= 0) return current
  const colPitch = geometry.cellWidth + geometry.gap
  const rowPitch = geometry.cellHeight + geometry.gap

  if (gestureType === 'move') {
    const dxCells = Math.round(delta.x / colPitch)
    const dyCells = Math.round(delta.y / rowPitch)
    const maxX = Math.max(0, 12 - current.w * 3)
    const maxY = Math.max(0, 12 - current.h)
    const newX = Math.max(0, Math.min(maxX, current.x + dxCells))
    const newY = Math.max(0, Math.min(maxY, current.y + dyCells))
    return { x: newX, y: newY, w: current.w, h: current.h }
  }

  // Resize.
  const dwUnits = Math.round(delta.x / (colPitch * 3))
  const dhCells = Math.round(delta.y / rowPitch)
  const maxW = Math.max(1, Math.min(4, Math.floor((12 - current.x) / 3)))
  const maxH = Math.max(1, Math.min(4, 12 - current.y))
  const newW = Math.max(1, Math.min(maxW, current.w + dwUnits))
  const newH = Math.max(1, Math.min(maxH, current.h + dhCells))
  return { x: current.x, y: current.y, w: newW, h: newH }
}

/** Internal: a `useRef` that always tracks `value`'s latest snapshot. */
export function useStateRef<T>(value: T): React.MutableRefObject<T> {
  const ref = useRef(value)
  useEffect(() => {
    ref.current = value
  }, [value])
  return ref
}
