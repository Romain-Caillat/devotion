import { afterEach, describe, expect, it, vi } from 'vitest'
import { act, fireEvent, render, screen } from '@testing-library/react'
import { BlockSelectionPlugin } from '@platejs/selection/react'
import type { PlateEditor } from 'platejs/react'
import { Plate, PlateContent, usePlateEditor } from 'platejs/react'

import { BasicBlocksKit } from '@/components/editor/plugins/basic-blocks-kit'
import { BlockMenuKit } from '@/components/editor/plugins/block-menu-kit'
import { DndKit } from '@/components/editor/plugins/dnd-kit'

import { BLOCK_GRIP_ATTR } from './block-context-menu'

let editor: PlateEditor

function Harness() {
  editor = usePlateEditor({
    plugins: [...BasicBlocksKit, ...BlockMenuKit, ...DndKit],
    value: [
      { id: 'b1', type: 'p', children: [{ text: 'One' }] },
      { id: 'b2', type: 'p', children: [{ text: 'Two' }] },
    ],
  })
  return (
    <Plate editor={editor}>
      <PlateContent />
    </Plate>
  )
}

function longPress(target: Element) {
  vi.useFakeTimers()
  try {
    fireEvent.touchStart(target, { touches: [{ clientX: 5, clientY: 5 }] })
    act(() => {
      vi.advanceTimersByTime(600)
    })
    fireEvent.touchEnd(target)
  } finally {
    vi.useRealTimers()
  }
}

const trigger = (container: HTMLElement) =>
  container.querySelector('[data-slot="context-menu-trigger"]')

afterEach(() => {
  vi.useRealTimers()
})

describe('block menu on touch', () => {
  it('opens with a long press on the grip and selects that block', async () => {
    const { container } = render(<Harness />)
    const grip = container.querySelector(`[${BLOCK_GRIP_ATTR}="b2"]`)!
    expect(grip).toBeTruthy()
    longPress(grip.querySelector('div') ?? grip)

    expect(await screen.findByRole('menuitem', { name: 'Turn into' })).toBeInTheDocument()
    expect([...editor.getOption(BlockSelectionPlugin, 'selectedIds')!]).toEqual(['b2'])
    expect(trigger(container)).toHaveAttribute('data-popup-open')
  })

  it('opens nothing on a long press on the text', () => {
    const { container } = render(<Harness />)
    longPress(screen.getByText('One'))
    expect(trigger(container)).not.toHaveAttribute('data-popup-open')
    expect(screen.queryByRole('menu')).toBeNull()
  })

  it('leaves a touch contextmenu on the text to the browser', () => {
    render(<Harness />)
    const event = new MouseEvent('contextmenu', { bubbles: true, cancelable: true })
    Object.defineProperty(event, 'pointerType', { value: 'touch' })
    screen.getByText('One').dispatchEvent(event)
    expect(event.defaultPrevented).toBe(false)
    expect(screen.queryByRole('menu')).toBeNull()
  })

  it('still opens on a mouse right-click on the block (desktop)', async () => {
    render(<Harness />)
    fireEvent.contextMenu(screen.getByText('Two'))
    expect(await screen.findByRole('menuitem', { name: 'Turn into' })).toBeInTheDocument()
    expect([...editor.getOption(BlockSelectionPlugin, 'selectedIds')!]).toEqual(['b2'])
  })
})
