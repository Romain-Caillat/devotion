import { describe, expect, it, vi } from 'vitest'
import { fireEvent, render, screen, waitFor } from '@testing-library/react'

import { ItemMenu, ItemMenuItem } from './item-menu'

function Harness({ disabled = false, onRename = vi.fn(), onDoubleClick = vi.fn() }) {
  return (
    <ItemMenu
      disabled={disabled}
      render={
        <button type="button" className="own-class" onDoubleClick={onDoubleClick}>
          Row
        </button>
      }
    >
      <ItemMenuItem onClick={onRename}>Rename</ItemMenuItem>
      <ItemMenuItem>Delete</ItemMenuItem>
    </ItemMenu>
  )
}

describe('ItemMenu', () => {
  it('wraps the item itself: no extra node, own class and handlers kept', () => {
    const onDoubleClick = vi.fn()
    const { container } = render(<Harness onDoubleClick={onDoubleClick} />)
    const item = screen.getByRole('button', { name: 'Row' })
    expect(item.parentElement).toBe(container)
    expect(item).toHaveClass('own-class')
    fireEvent.doubleClick(item)
    expect(onDoubleClick).toHaveBeenCalled()
  })

  it('opens on right-click and runs the chosen action', async () => {
    const onRename = vi.fn()
    render(<Harness onRename={onRename} />)
    fireEvent.contextMenu(screen.getByRole('button', { name: 'Row' }))
    fireEvent.click(await screen.findByRole('menuitem', { name: 'Rename' }))
    expect(onRename).toHaveBeenCalled()
  })

  it('opens on a long press', async () => {
    vi.useFakeTimers()
    try {
      render(<Harness />)
      const item = screen.getByRole('button', { name: 'Row' })
      fireEvent.touchStart(item, { touches: [{ clientX: 5, clientY: 5 }] })
      vi.advanceTimersByTime(600)
      fireEvent.touchEnd(item)
    } finally {
      vi.useRealTimers()
    }
    expect(await screen.findByRole('menu')).toBeInTheDocument()
  })

  it.each([
    ['Shift+F10', { key: 'F10', shiftKey: true }],
    ['the Menu key', { key: 'ContextMenu' }],
  ])('opens with %s on the focused item, arrows move through it', async (_, keys) => {
    render(<Harness />)
    const item = screen.getByRole('button', { name: 'Row' })
    item.focus()
    fireEvent.keyDown(item, keys)
    const menu = await screen.findByRole('menu')
    await waitFor(() => expect(menu.contains(document.activeElement)).toBe(true))
    fireEvent.keyDown(document.activeElement!, { key: 'ArrowDown' })
    await waitFor(() =>
      expect(document.activeElement?.textContent).toMatch(/Rename|Delete/),
    )
  })

  it('a nested item opens only its own menu from the keyboard', async () => {
    render(
      <ItemMenu
        render={
          <div tabIndex={0}>
            <ItemMenu render={<button type="button">Inner</button>}>
              <ItemMenuItem>Inner action</ItemMenuItem>
            </ItemMenu>
          </div>
        }
      >
        <ItemMenuItem>Outer action</ItemMenuItem>
      </ItemMenu>,
    )
    fireEvent.keyDown(screen.getByRole('button', { name: 'Inner' }), { key: 'F10', shiftKey: true })
    await screen.findByRole('menuitem', { name: 'Inner action' })
    expect(screen.getAllByRole('menu')).toHaveLength(1)
    expect(screen.queryByRole('menuitem', { name: 'Outer action' })).toBeNull()
  })

  it('disabled: no menu, the native one is left alone', () => {
    render(<Harness disabled />)
    const item = screen.getByRole('button', { name: 'Row' })
    expect(fireEvent.contextMenu(item)).toBe(true)
    fireEvent.keyDown(item, { key: 'F10', shiftKey: true })
    expect(screen.queryByRole('menu')).toBeNull()
  })
})
