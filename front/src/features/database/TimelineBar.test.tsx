import { render, screen, fireEvent } from '@testing-library/react'
import { describe, it, expect, vi } from 'vitest'
import { TimelineBar } from './TimelineBar'

function setup(overrides: Partial<Parameters<typeof TimelineBar>[0]> = {}) {
  const props = {
    entryId: 'entry-1',
    title: 'Tarte aux pommes',
    dateLabel: '15 April 2026',
    barWidthPx: 156,
    onClick: vi.fn(),
    onDragStart: vi.fn(),
    onDrag: vi.fn(),
    onDragEnd: vi.fn(),
    onDragCancel: vi.fn(),
    ...overrides,
  }
  render(<TimelineBar {...props} />)
  return props
}

describe('TimelineBar', () => {
  it('renders with title text and aria-label combining title + date', () => {
    setup()
    const button = screen.getByRole('button', {
      name: 'Tarte aux pommes on 15 April 2026 — open',
    })
    expect(button).toBeInTheDocument()
    expect(button).toHaveTextContent('Tarte aux pommes')
  })

  it('fires onClick on a plain click (no drag intent)', () => {
    const props = setup()
    const button = screen.getByRole('button')
    fireEvent.click(button)
    expect(props.onClick).toHaveBeenCalledTimes(1)
    expect(props.onDragStart).not.toHaveBeenCalled()
    expect(props.onDragEnd).not.toHaveBeenCalled()
  })

  it('fires onClick when pointer wobbles below the drag threshold then releases', () => {
    const props = setup()
    const button = screen.getByRole('button')
    fireEvent.pointerDown(button, { clientX: 100, button: 0, pointerId: 1 })
    // Tiny wobble below the 5-px threshold — still treated as a click.
    fireEvent.pointerMove(button, { clientX: 102, pointerId: 1 })
    fireEvent.pointerUp(button, { clientX: 102, pointerId: 1 })
    // The native click event would normally follow pointerup; simulate it.
    fireEvent.click(button)
    expect(props.onClick).toHaveBeenCalledTimes(1)
    expect(props.onDragStart).not.toHaveBeenCalled()
    expect(props.onDragEnd).not.toHaveBeenCalled()
  })

  it('fires onDragStart, onDrag, onDragEnd in order when moved past threshold', () => {
    const props = setup()
    const button = screen.getByRole('button')
    fireEvent.pointerDown(button, { clientX: 100, button: 0, pointerId: 1 })
    // First move past threshold → onDragStart + onDrag.
    fireEvent.pointerMove(button, { clientX: 110, pointerId: 1 })
    // Continued move → onDrag again.
    fireEvent.pointerMove(button, { clientX: 130, pointerId: 1 })
    fireEvent.pointerUp(button, { clientX: 130, pointerId: 1 })
    // Browsers may emit a synthetic click after a drag; the bar must
    // suppress it via the didDragRef guard.
    fireEvent.click(button)

    expect(props.onDragStart).toHaveBeenCalledTimes(1)
    expect(props.onDrag).toHaveBeenCalled()
    expect(props.onDragEnd).toHaveBeenCalledTimes(1)
    // onClick MUST NOT fire on a drag gesture.
    expect(props.onClick).not.toHaveBeenCalled()
    expect(props.onDragCancel).not.toHaveBeenCalled()
  })

  it('fires onDragCancel when Escape is pressed mid-drag', () => {
    const props = setup()
    const button = screen.getByRole('button')
    fireEvent.pointerDown(button, { clientX: 100, button: 0, pointerId: 1 })
    fireEvent.pointerMove(button, { clientX: 120, pointerId: 1 })
    fireEvent.keyDown(button, { key: 'Escape' })

    expect(props.onDragCancel).toHaveBeenCalledTimes(1)
    expect(props.onClick).not.toHaveBeenCalled()
    expect(props.onDragEnd).not.toHaveBeenCalled()
  })

  it('marks aria-busy when isOptimistic is true', () => {
    setup({ isOptimistic: true })
    const button = screen.getByRole('button')
    expect(button).toHaveAttribute('aria-busy', 'true')
  })

  it('Enter key activates the bar (keyboard equivalent of click)', () => {
    const props = setup()
    const button = screen.getByRole('button')
    fireEvent.keyDown(button, { key: 'Enter' })
    expect(props.onClick).toHaveBeenCalledTimes(1)
  })
})
