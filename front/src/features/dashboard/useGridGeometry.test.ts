import { describe, expect, it } from 'vitest'
import { ROW_HEIGHT_PX, snapDragDelta } from './useGridGeometry'

describe('snapDragDelta', () => {
  // Pick round-numbered cell metrics so the tests read cleanly:
  // cellWidth = 100 px, cellHeight = ROW_HEIGHT_PX = 120 px, gap = 16 px.
  // colPitch = 116, rowPitch = 136. (3-col w-unit pitch = 116 * 3 = 348.)
  const geometry = { cellWidth: 100, cellHeight: ROW_HEIGHT_PX, gap: 16 }

  it('move — drag delta of one column right snaps to entry.x + 1', () => {
    const out = snapDragDelta(
      { x: 116, y: 0 },
      geometry,
      { x: 2, y: 0, w: 1, h: 2 },
      'move',
    )
    expect(out).toEqual({ x: 3, y: 0, w: 1, h: 2 })
  })

  it('move — fractional drag (Math.round) snaps to nearest column', () => {
    // dx = 116 * 2.4 → round to 2 cells.
    const out = snapDragDelta(
      { x: 116 * 2.4, y: 0 },
      geometry,
      { x: 1, y: 0, w: 1, h: 2 },
      'move',
    )
    expect(out.x).toBe(3)
  })

  it('move — clamps to the right edge (x + w*3 ≤ 12)', () => {
    // current.x = 6, current.w = 2 (so max x = 12 - 6 = 6). Drag +5 → clamp to 6.
    const out = snapDragDelta(
      { x: 116 * 5, y: 0 },
      geometry,
      { x: 6, y: 0, w: 2, h: 2 },
      'move',
    )
    expect(out.x).toBe(6)
  })

  it('resize — drag the corner one w-unit right snaps to entry.w + 1', () => {
    // dwPitch = 116 * 3 = 348. delta.x = 348 → +1 unit.
    const out = snapDragDelta(
      { x: 348, y: 0 },
      geometry,
      { x: 0, y: 0, w: 1, h: 2 },
      'resize',
    )
    expect(out).toEqual({ x: 0, y: 0, w: 2, h: 2 })
  })

  it('resize — clamps w at 4 (epic AC: 1×1 to 4×4)', () => {
    // current.w = 4, drag +1 → clamp to 4.
    const out = snapDragDelta(
      { x: 348, y: 0 },
      geometry,
      { x: 0, y: 0, w: 4, h: 4 },
      'resize',
    )
    expect(out.w).toBe(4)
  })

  it('resize — clamps h at 1 minimum', () => {
    // current.h = 1, drag -1 row → clamp to 1.
    const out = snapDragDelta(
      { x: 0, y: -136 },
      geometry,
      { x: 0, y: 0, w: 1, h: 1 },
      'resize',
    )
    expect(out.h).toBe(1)
  })

  it('returns current unchanged when geometry has not been measured yet', () => {
    const unmeasured = { cellWidth: 0, cellHeight: ROW_HEIGHT_PX, gap: 0 }
    const out = snapDragDelta(
      { x: 1000, y: 1000 },
      unmeasured,
      { x: 2, y: 2, w: 2, h: 2 },
      'move',
    )
    expect(out).toEqual({ x: 2, y: 2, w: 2, h: 2 })
  })
})
