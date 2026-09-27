import { fireEvent, render, screen, waitFor } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { MemoryRouter, Route, Routes } from 'react-router'
import { TableView } from './TableView'
import type { Block } from '@/lib/types'
import { makeBlock, stubViewport } from '@/test-fixtures'

vi.mock('@/lib/api', () => ({
  ApiError: class ApiError extends Error {},
  addProperty: vi.fn(),
  updatePropertyTags: vi.fn(),
  createEntry: vi.fn(),
  updateEntryValues: vi.fn(),
  listFilteredCollectionEntries: vi.fn(async () => []),
  updateViewConfig: vi.fn(),
  updateBlock: vi.fn(),
  getBlocksByIds: vi.fn(async () => []),
  deleteBlock: vi.fn(async () => undefined),
  duplicatePage: vi.fn(),
}))

vi.mock('@/lib/useBlockChangeSubscription', () => ({
  useBlockChangeSubscription: vi.fn(),
}))

import { createEntry, deleteBlock, listFilteredCollectionEntries } from '@/lib/api'

const collection = makeBlock('col-1', {
  type: 'collection',
  properties: {
    title: 'Groceries',
    schema: [
      { name: 'Title', type: 'text' },
      { name: 'Aisle', type: 'text' },
      { name: 'Qty', type: 'number' },
    ],
  },
})
const view = makeBlock('view-1', {
  type: 'collection-view',
  parentId: 'col-1',
  properties: { viewType: 'table' },
})
const entry = (id: string, title: string, values: Record<string, unknown>): Block =>
  makeBlock(id, { parentId: 'col-1', properties: { title, values } })

function renderTable(readOnly = false) {
  return render(
    <MemoryRouter initialEntries={['/database/col-1']}>
      <Routes>
        <Route
          path="/database/:id"
          element={
            <TableView
              collection={collection}
              viewBlock={view}
              onCollectionUpdated={vi.fn()}
              readOnly={readOnly}
            />
          }
        />
        <Route path="/page/:id" element={<p>Entry page</p>} />
      </Routes>
    </MemoryRouter>,
  )
}

describe('TableView on a phone (platform/adapt-mobile-layout)', () => {
  let restore: () => void
  beforeEach(() => {
    vi.clearAllMocks()
    restore = stubViewport(true)
    vi.mocked(listFilteredCollectionEntries).mockResolvedValue([
      entry('e-1', 'Milk', { Aisle: 'Dairy', Qty: 2 }),
      entry('e-2', 'Bread', {}),
    ])
  })
  afterEach(() => restore())

  it('lists entries as cards with their filled properties, not as a table', async () => {
    renderTable()
    const milk = await screen.findByRole('link', { name: 'Open entry Milk' })
    expect(milk).toHaveTextContent('Aisle')
    expect(milk).toHaveTextContent('Dairy')
    expect(screen.getByRole('link', { name: 'Open entry Bread' })).toBeInTheDocument()
    expect(screen.queryByRole('table')).not.toBeInTheDocument()
  })

  it('opens the entry page when a card is tapped', async () => {
    renderTable()
    fireEvent.click(await screen.findByRole('link', { name: 'Open entry Milk' }))
    expect(await screen.findByText('Entry page')).toBeInTheDocument()
  })

  it('creates an entry and opens it from the "New entry" button', async () => {
    vi.mocked(createEntry).mockResolvedValue(entry('e-3', '', {}))
    renderTable()
    fireEvent.click(await screen.findByRole('button', { name: 'Create new entry' }))
    await waitFor(() => expect(createEntry).toHaveBeenCalledWith('col-1', {}, expect.any(String)))
    expect(await screen.findByText('Entry page')).toBeInTheDocument()
  })

  it('offers no creation on the read-only surface', async () => {
    renderTable(true)
    await screen.findByRole('link', { name: 'Open entry Milk' })
    expect(screen.queryByRole('button', { name: 'Create new entry' })).not.toBeInTheDocument()
  })

  it('a long press on a card opens the entry menu; Delete trashes it after a confirm', async () => {
    renderTable()
    const milk = await screen.findByRole('link', { name: 'Open entry Milk' })
    vi.useFakeTimers()
    try {
      fireEvent.touchStart(milk, { touches: [{ clientX: 5, clientY: 5 }] })
      vi.advanceTimersByTime(600)
      fireEvent.touchEnd(milk)
    } finally {
      vi.useRealTimers()
    }
    fireEvent.click(await screen.findByRole('menuitem', { name: 'Delete' }))
    fireEvent.click(await screen.findByRole('button', { name: 'Delete' }))
    await waitFor(() => expect(deleteBlock).toHaveBeenCalledWith('e-1'))
    await waitFor(() =>
      expect(screen.queryByRole('link', { name: 'Open entry Milk' })).not.toBeInTheDocument(),
    )
  })

  it('read-only: the card menu offers Open only', async () => {
    renderTable(true)
    fireEvent.contextMenu(await screen.findByRole('link', { name: 'Open entry Milk' }))
    await screen.findByRole('menu')
    expect(screen.getAllByRole('menuitem').map((i) => i.textContent)).toEqual(['Open'])
  })
})
