import { render, screen, fireEvent, waitFor } from '@testing-library/react'
import { describe, it, expect, vi, beforeEach } from 'vitest'
import { MemoryRouter } from 'react-router'
import { GalleryCard } from './GalleryCard'
import type { Block, Property } from '@/lib/types'

const navigateMock = vi.fn()
vi.mock('react-router', async () => {
  const actual = await vi.importActual<typeof import('react-router')>('react-router')
  return {
    ...actual,
    useNavigate: () => navigateMock,
  }
})

function entry(
  id: string,
  title: string | undefined,
  options: { cover?: string | null; values?: Record<string, unknown> } = {},
): Block {
  return {
    id,
    type: 'page',
    parentId: 'collection-uuid-1',
    sortOrder: 0,
    version: 1,
    properties: {
      ...(title !== undefined ? { title } : {}),
      values: options.values ?? {},
      ...(options.cover !== undefined ? { cover: options.cover } : {}),
    },
    encryptionTier: 4,
    alive: true,
    createdBy: null,
    updatedBy: null,
    createdAt: '2026-04-25T00:00:00Z',
    updatedAt: '2026-04-25T00:00:00Z',
  }
}

const SCHEMA: Property[] = [
  { name: 'Title', type: 'text', semanticTags: [], decorators: [], behavioralTags: [], options: [] },
  { name: 'Difficulty', type: 'text', semanticTags: [], decorators: [], behavioralTags: [], options: [] },
  { name: 'Time', type: 'text', semanticTags: [], decorators: [], behavioralTags: [], options: [] },
  { name: 'Servings', type: 'number', semanticTags: [], decorators: [], behavioralTags: [], options: [] },
]

function withRouter(ui: React.ReactElement) {
  return (
    <MemoryRouter>
      <ul>{ui}</ul>
    </MemoryRouter>
  )
}

beforeEach(() => {
  navigateMock.mockReset()
})

describe('GalleryCard', () => {
  it('falls back to "Untitled" when title is missing', () => {
    render(withRouter(<GalleryCard entry={entry('e1', undefined)} schema={SCHEMA} />))
    expect(screen.getByText('Untitled')).toBeInTheDocument()
  })

  it('renders up to 3 property previews in schema order', () => {
    const e = entry('e1', 'Pasta', {
      values: { Difficulty: 'Easy', Time: '30 min', Servings: 4 },
    })
    render(withRouter(<GalleryCard entry={e} schema={SCHEMA} />))
    const dts = screen.getAllByText(/Difficulty|Time|Servings/)
    // 3 <dt> labels rendered
    expect(dts.length).toBe(3)
  })

  it('skips empty values in previews', () => {
    const e = entry('e1', 'Pasta', {
      values: { Difficulty: '', Time: '30 min' },
    })
    render(withRouter(<GalleryCard entry={e} schema={SCHEMA} />))
    expect(screen.queryByText('Difficulty')).not.toBeInTheDocument()
    expect(screen.getByText('Time')).toBeInTheDocument()
  })

  it('navigates to /page/{id} on click', () => {
    render(withRouter(<GalleryCard entry={entry('e1', 'X')} schema={SCHEMA} />))
    fireEvent.click(screen.getByRole('button', { name: /X — open/ }))
    expect(navigateMock).toHaveBeenCalledWith('/page/e1')
  })

  it('renders the placeholder icon when cover is missing', () => {
    const { container } = render(
      withRouter(<GalleryCard entry={entry('e1', 'No cover')} schema={SCHEMA} />),
    )
    expect(container.querySelector('img')).toBeNull()
  })

  it('renders <img alt=""> when cover is present (button aria-label carries the title)', () => {
    const { container } = render(
      withRouter(
        <GalleryCard
          entry={entry('e1', 'With cover', { cover: 'https://example/c.jpg' })}
          schema={SCHEMA}
        />,
      ),
    )
    const img = container.querySelector('img')
    expect(img).not.toBeNull()
    expect(img).toHaveAttribute('src', 'https://example/c.jpg')
    expect(img).toHaveAttribute('alt', '')
  })

  describe('entry menu', () => {
    const actions = () => ({ onOpen: vi.fn(), onDuplicate: vi.fn(), onDelete: vi.fn() })

    it('right-click opens Open / Duplicate / Delete for this entry', async () => {
      const a = actions()
      const e = entry('e1', 'Soup')
      render(withRouter(<GalleryCard entry={e} schema={SCHEMA} actions={a} />))
      fireEvent.contextMenu(screen.getByRole('button', { name: /Soup — open/ }))
      await screen.findByRole('menu')
      expect(screen.getAllByRole('menuitem').map((i) => i.textContent)).toEqual([
        'Open',
        'Duplicate',
        'Delete',
      ])
      fireEvent.click(screen.getByRole('menuitem', { name: 'Duplicate' }))
      expect(a.onDuplicate).toHaveBeenCalledWith(e)
      expect(navigateMock).not.toHaveBeenCalled()
    })

    it('a long press opens it on touch', async () => {
      render(withRouter(<GalleryCard entry={entry('e1', 'Soup')} schema={SCHEMA} actions={actions()} />))
      const card = screen.getByRole('button', { name: /Soup — open/ })
      vi.useFakeTimers()
      try {
        fireEvent.touchStart(card, { touches: [{ clientX: 5, clientY: 5 }] })
        vi.advanceTimersByTime(600)
        fireEvent.touchEnd(card)
      } finally {
        vi.useRealTimers()
      }
      expect(await screen.findByRole('menu')).toBeInTheDocument()
    })

    it('Shift+F10 on the focused card opens it', async () => {
      render(withRouter(<GalleryCard entry={entry('e1', 'Soup')} schema={SCHEMA} actions={actions()} />))
      const card = screen.getByRole('button', { name: /Soup — open/ })
      card.focus()
      fireEvent.keyDown(card, { key: 'F10', shiftKey: true })
      const menu = await screen.findByRole('menu')
      await waitFor(() => expect(menu.contains(document.activeElement)).toBe(true))
    })

    it('no actions: the native menu stays', () => {
      render(withRouter(<GalleryCard entry={entry('e1', 'Soup')} schema={SCHEMA} />))
      fireEvent.contextMenu(screen.getByRole('button', { name: /Soup — open/ }))
      expect(screen.queryByRole('menu')).toBeNull()
    })
  })
})
