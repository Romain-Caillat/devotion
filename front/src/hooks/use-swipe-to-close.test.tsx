import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { fireEvent, render, screen, waitFor } from '@testing-library/react'
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu'
import { Popover, PopoverContent, PopoverTrigger } from '@/components/ui/popover'
import { stubViewport } from '@/test-fixtures'

// `platform/adapt-mobile-layout` — bottom sheets close when pulled down.

function PopoverSheet({ sheet = true }: { sheet?: boolean }) {
  return (
    <Popover>
      <PopoverTrigger>Open</PopoverTrigger>
      <PopoverContent sheet={sheet}>
        <p>Sheet body</p>
      </PopoverContent>
    </Popover>
  )
}

function popup(): HTMLElement {
  const el = document.querySelector<HTMLElement>('[data-slot="popover-content"]')
  if (!el) throw new Error('popover not open')
  return el
}

/** Drags one finger from (x, y0) to (x + dx, y1) on `el`. */
function swipe(el: HTMLElement, y0: number, y1: number, dx = 0) {
  fireEvent.touchStart(el, { touches: [{ clientX: 100, clientY: y0 }] })
  fireEvent.touchMove(el, { touches: [{ clientX: 100 + dx / 2, clientY: (y0 + y1) / 2 }] })
  fireEvent.touchMove(el, { touches: [{ clientX: 100 + dx, clientY: y1 }] })
  fireEvent.touchEnd(el, { touches: [] })
}

async function openPopover() {
  fireEvent.click(screen.getByText('Open'))
  await screen.findByText('Sheet body')
}

describe('swipe down to close a bottom sheet', () => {
  let restore: () => void
  beforeEach(() => {
    restore = stubViewport(true)
    // Slow gestures: none of these swipes counts as a flick.
    let now = 0
    vi.spyOn(Date, 'now').mockImplementation(() => (now += 1000))
  })
  afterEach(() => {
    vi.restoreAllMocks()
    restore()
  })

  it('closes a popover sheet on a long downward pull', async () => {
    render(<PopoverSheet />)
    await openPopover()
    swipe(popup(), 100, 300)
    await waitFor(() => expect(screen.queryByText('Sheet body')).not.toBeInTheDocument())
  })

  it('follows the finger and springs back on a short pull', async () => {
    render(<PopoverSheet />)
    await openPopover()
    const el = popup()
    fireEvent.touchStart(el, { touches: [{ clientX: 100, clientY: 100 }] })
    fireEvent.touchMove(el, { touches: [{ clientX: 100, clientY: 130 }] })
    expect(el.style.translate).toBe('0 30px')
    fireEvent.touchEnd(el, { touches: [] })
    expect(el.style.translate).toBe('')
    expect(screen.getByText('Sheet body')).toBeInTheDocument()
  })

  it('ignores an upward swipe', async () => {
    render(<PopoverSheet />)
    await openPopover()
    swipe(popup(), 300, 50)
    expect(screen.getByText('Sheet body')).toBeInTheDocument()
  })

  it('ignores a mostly sideways swipe', async () => {
    render(<PopoverSheet />)
    await openPopover()
    swipe(popup(), 100, 200, 300)
    expect(screen.getByText('Sheet body')).toBeInTheDocument()
  })

  it('leaves in-sheet scrolling alone when the sheet is not at its top', async () => {
    render(<PopoverSheet />)
    await openPopover()
    const el = popup()
    el.scrollTop = 40
    swipe(el, 100, 300)
    expect(screen.getByText('Sheet body')).toBeInTheDocument()
  })

  it('leaves an inner list alone when it is scrolled down', async () => {
    render(
      <Popover>
        <PopoverTrigger>Open</PopoverTrigger>
        <PopoverContent sheet>
          <div data-testid="inner-list" style={{ overflowY: 'auto' }}>
            <p>Sheet body</p>
          </div>
        </PopoverContent>
      </Popover>,
    )
    await openPopover()
    const inner = screen.getByTestId('inner-list')
    inner.scrollTop = 40
    swipe(screen.getByText('Sheet body'), 100, 300)
    expect(screen.getByText('Sheet body')).toBeInTheDocument()
  })

  it('does nothing for a popover that is not a sheet', async () => {
    render(<PopoverSheet sheet={false} />)
    await openPopover()
    swipe(popup(), 100, 300)
    expect(screen.getByText('Sheet body')).toBeInTheDocument()
  })

  it('closes a dropdown menu sheet too', async () => {
    render(
      <DropdownMenu>
        <DropdownMenuTrigger>Menu</DropdownMenuTrigger>
        <DropdownMenuContent sheet>
          <DropdownMenuItem>First action</DropdownMenuItem>
        </DropdownMenuContent>
      </DropdownMenu>,
    )
    fireEvent.click(screen.getByText('Menu'))
    await screen.findByText('First action')
    const el = document.querySelector<HTMLElement>('[data-slot="dropdown-menu-content"]')!
    swipe(el, 100, 300)
    await waitFor(() => expect(screen.queryByText('First action')).not.toBeInTheDocument())
  })
})

describe('swipe down on desktop', () => {
  it('is inert: a sheet popover is an ordinary popover there', async () => {
    render(<PopoverSheet />)
    await openPopover()
    swipe(popup(), 100, 300)
    expect(screen.getByText('Sheet body')).toBeInTheDocument()
  })
})
