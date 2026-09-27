import { render, screen } from '@testing-library/react'
import { describe, expect, it, vi } from 'vitest'
import { KanbanColumnTabs, type KanbanColumnTabItem } from './KanbanColumnTabs'

const columns: KanbanColumnTabItem[] = ['To do', 'Doing', 'Review', 'Done'].map((label) => ({
  option: { id: label, name: label, color: 'gray' },
  label,
  count: 1,
}))

/** jsdom has no layout: give each tab a 100px slot in a 150px strip. */
function layOut(strip: HTMLElement) {
  Object.defineProperty(strip, 'clientWidth', { configurable: true, value: 150 })
  strip.getBoundingClientRect = () => ({ left: 0, width: 150 }) as DOMRect
  Array.from(strip.children).forEach((child, i) => {
    ;(child as HTMLElement).getBoundingClientRect = () =>
      ({ left: i * 100 - strip.scrollLeft, width: 100 }) as DOMRect
  })
}

describe('KanbanColumnTabs', () => {
  it('scrolls sideways without a visible scrollbar or vertical overflow', () => {
    render(<KanbanColumnTabs columns={columns} activeIndex={0} onPick={vi.fn()} />)
    const strip = screen.getByRole('group', { name: 'Kanban columns' })
    expect(strip).toHaveClass('overflow-x-auto', 'overflow-y-hidden', 'scrollbar-hide')
    expect(strip).not.toHaveClass('pb-1')
  })

  it('scrolls the active tab into the strip when it changes', () => {
    const { rerender } = render(
      <KanbanColumnTabs columns={columns} activeIndex={0} onPick={vi.fn()} />,
    )
    const strip = screen.getByRole('group', { name: 'Kanban columns' })
    layOut(strip)
    rerender(<KanbanColumnTabs columns={columns} activeIndex={3} onPick={vi.fn()} />)
    // The fourth tab spans 300..400: the 150px strip must end at 400.
    expect(strip.scrollLeft).toBe(250)
    rerender(<KanbanColumnTabs columns={columns} activeIndex={1} onPick={vi.fn()} />)
    expect(strip.scrollLeft).toBe(100)
  })
})
