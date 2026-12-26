import { act, fireEvent, render, screen } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { PluginDial } from './PluginDial'

const run = vi.fn(async () => {})
const part = {
  type: 'dial' as const,
  action: 'input',
  key: null,
  label: 'Knob',
  src: 'data:image/svg+xml;base64,PHN2Zy8+',
  alt: '60 %',
  scale: null as { level: number; step: number } | null,
}

let tell: (level: number) => void
const pointsAt = (el: HTMLElement) => Number(/rotate\((.*)deg/.exec(el.querySelector('g')!.style.transform)![1])

/** 200 px wide, centred on (100, 100). */
function dial(scale = part.scale) {
  const { rerender } = render(<PluginDial part={part} run={run} />)
  rerender(<PluginDial part={{ ...part, scale }} run={run} />)
  tell = (level) => rerender(<PluginDial part={{ ...part, scale: { level, step: 0.05 } }} run={run} />)
  const it = screen.getByRole('application', { name: 'Knob' })
  it.getBoundingClientRect = () => new DOMRect(0, 0, 200, 200)
  return it
}
const at = (x: number, y: number) => ({ pointerId: 1, button: 0, clientX: x, clientY: y })
/** A point of the ring, in degrees, clockwise from the right. */
const ring = (deg: number) => at(100 + 90 * Math.cos((deg * Math.PI) / 180), 100 + 90 * Math.sin((deg * Math.PI) / 180))
const drag = (el: HTMLElement, ...points: ReturnType<typeof at>[]) => {
  fireEvent.pointerDown(el, points[0])
  for (const p of points.slice(1)) fireEvent.pointerMove(el, p)
  fireEvent.pointerUp(el, points.at(-1))
}
const settle = () => act(() => vi.advanceTimersByTimeAsync(2000))
const sent = () => (run.mock.calls as unknown[][]).map(([, , value]) => value)

beforeEach(() => {
  vi.useFakeTimers()
})
afterEach(() => {
  vi.useRealTimers()
  run.mockClear()
})

describe('PluginDial', () => {
  it('turns by notches, both ways and across the left side', async () => {
    const el = dial()
    drag(el, ring(0), ring(10), ring(16))
    await settle()
    drag(el, ring(170), ring(-170), ring(-159)) // 31 degrees clockwise, through 180
    await settle()
    drag(el, ring(-90), ring(-106))
    await settle()
    const total = (sent() as { value: number }[]).map((g) => g.value)
    expect(total).toEqual([1, 1, 1, -1])
    expect(run).toHaveBeenCalledWith('input', null, { kind: 'turn', value: 1 })
  })

  it('adds up the turns while a message is on its way, and keeps the order', async () => {
    const el = dial()
    drag(el, ring(0), ring(16), ring(32), ring(48), ring(64))
    drag(el, at(140, 100), at(60, 104))
    await settle()
    expect(sent()).toEqual([
      { kind: 'turn', value: 1 },
      { kind: 'turn', value: 3 },
      { kind: 'swipe', value: 'left' },
    ])
  })

  it('tells swipes from taps, and ignores what is neither', async () => {
    const el = dial()
    drag(el, at(60, 100), at(140, 104))
    drag(el, at(100, 140), at(104, 60))
    drag(el, at(100, 60), at(104, 140))
    drag(el, at(100, 100), at(103, 98))
    drag(el, at(100, 100), at(115, 100)) // neither
    fireEvent.pointerDown(el, at(100, 100)) // taken over by the system
    fireEvent.pointerCancel(el, at(100, 100))
    fireEvent.pointerUp(el, at(100, 100))
    await settle()
    expect(sent()).toEqual([
      { kind: 'swipe', value: 'right' },
      { kind: 'swipe', value: 'up' },
      { kind: 'swipe', value: 'down' },
      { kind: 'tap' },
    ])
  })

  it('points at the level, and brings it under the finger', async () => {
    const el = dial({ level: 0.6, step: 0.05 })
    expect(pointsAt(el)).toBeCloseTo(27) // 0.6 of 270 degrees, from -135
    drag(el, ring(0), ring(14), ring(28)) // 13.5 degrees a notch
    expect(pointsAt(el)).toBeCloseTo(55)
    act(() => tell(0.65)) // on its way: the ring does not jump back
    expect(pointsAt(el)).toBeCloseTo(55)
    await settle()
    expect(sent()).toEqual([{ kind: 'turn', value: 1 }, { kind: 'turn', value: 1 }])
    act(() => tell(0.7))
    expect(pointsAt(el)).toBeCloseTo(54)
    act(() => tell(0)) // changed elsewhere
    expect(pointsAt(el)).toBeCloseTo(-135)
  })

  it('stops at both ends, and gets there from between two notches', async () => {
    const el = dial({ level: 0.13, step: 0.05 })
    drag(el, ring(0), ring(-30), ring(-60), ring(-90))
    await settle()
    const turns = () => (sent() as { value: number }[]).reduce((sum, g) => sum + g.value, 0)
    expect(turns()).toBe(-3)
    run.mockClear()
    act(() => tell(1))
    drag(el, ring(0), ring(30))
    await settle()
    expect(run).not.toHaveBeenCalled()
  })

  it('works from the keyboard', async () => {
    const el = dial()
    for (const key of ['+', 'ArrowRight', 'Enter', 'x']) fireEvent.keyDown(el, { key })
    fireEvent.keyDown(el, { key: '-', ctrlKey: true }) // the browser's zoom
    await settle()
    expect(sent()).toEqual([{ kind: 'turn', value: 1 }, { kind: 'swipe', value: 'left' }, { kind: 'tap' }])
  })
})
