import { describe, expect, it } from 'vitest'
import { placeWidget, ROW_HEIGHT_PX, snapDragDelta } from './useGridGeometry'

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

describe('placeWidget', () => {
  const at = (id: string, x: number, y: number, w = 1, h = 1) => ({ id, x, y, w, h })

  it('swaps two neighbours of the same size', () => {
    const next = placeWidget([at('a', 0, 0), at('b', 3, 0)], 'a', { x: 3, y: 0, w: 1, h: 1 })
    expect(next).toEqual([at('a', 3, 0), at('b', 0, 0)])
  })

  it('moves every covered widget aside, and leaves the others untouched', () => {
    const far = at('far', 9, 5)
    const next = placeWidget([at('a', 0, 0), at('b', 3, 0), at('c', 0, 1), far], 'a', {
      x: 0,
      y: 0,
      w: 2,
      h: 2,
    })!
    const cells = next.flatMap((e) =>
      Array.from({ length: e.w * 3 * e.h }, (_, i) => `${e.x + (i % (e.w * 3))},${e.y + Math.floor(i / (e.w * 3))}`),
    )
    expect(new Set(cells).size).toBe(cells.length)
    expect(next[3]).toBe(far)
  })

  it('refuses a move that leaves another widget no room', () => {
    const full = [0, 4, 8].map((y) => at(`w${y}`, 0, y, 4, 4))
    expect(placeWidget([...full.slice(0, 2), at('w8', 0, 8, 4, 3)], 'w8', { x: 0, y: 6, w: 4, h: 3 })).toBeNull()
  })
})
