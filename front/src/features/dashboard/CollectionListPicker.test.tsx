import { afterEach, describe, expect, it, vi } from 'vitest'
import { fireEvent, render, screen, waitFor } from '@testing-library/react'
import { CollectionListPicker } from './CollectionListPicker'
import type { Block } from '@/lib/types'

const collections: Block[] = [
  {
    id: 'a',
    type: 'collection',
    parentId: null,
    sortOrder: 0,
    version: 1,
    properties: { title: 'Tasks', schema: [] },
    encryptionTier: 4,
    alive: true,
    createdBy: null,
    updatedBy: null,
    createdAt: '',
    updatedAt: '',
  },
  {
    id: 'b',
    type: 'collection',
    parentId: null,
    sortOrder: 1,
    version: 1,
    properties: { title: 'Recipes', schema: [] },
    encryptionTier: 4,
    alive: true,
    createdBy: null,
    updatedBy: null,
    createdAt: '',
    updatedAt: '',
  },
  // Pages and dashboards in the page tree must NOT show up in the
  // picker — only alive collections.
  {
    id: 'c',
    type: 'page',
    parentId: null,
    sortOrder: 0,
    version: 1,
    properties: { title: 'Notes' },
    encryptionTier: 4,
    alive: true,
    createdBy: null,
    updatedBy: null,
    createdAt: '',
    updatedAt: '',
  },
]

vi.mock('@/lib/api', () => ({
  listPageTree: vi.fn(),
  // apiErrorMessage checks `instanceof ApiError`; the mock must export it.
  ApiError: class ApiError extends Error {
    code?: string
  },
}))

import { listPageTree } from '@/lib/api'

afterEach(() => vi.clearAllMocks())

describe('CollectionListPicker (Story 3.2)', () => {
  it('renders only alive collections, not pages', async () => {
    vi.mocked(listPageTree).mockResolvedValue(collections)
    render(<CollectionListPicker value={undefined} onSelect={() => {}} />)
    await waitFor(() => {
      expect(screen.getByRole('option', { name: 'Tasks' })).toBeInTheDocument()
    })
    expect(screen.getByRole('option', { name: 'Recipes' })).toBeInTheDocument()
    expect(screen.queryByRole('option', { name: 'Notes' })).toBeNull()
  })

  it('client-side filters via the search input', async () => {
    vi.mocked(listPageTree).mockResolvedValue(collections)
    render(<CollectionListPicker value={undefined} onSelect={() => {}} />)
    await waitFor(() => {
      expect(screen.getByRole('option', { name: 'Tasks' })).toBeInTheDocument()
    })
    const search = screen.getByPlaceholderText(/search databases/i)
    fireEvent.change(search, { target: { value: 'reci' } })
    await waitFor(() => {
      expect(screen.queryByRole('option', { name: 'Tasks' })).toBeNull()
    })
    expect(screen.getByRole('option', { name: 'Recipes' })).toBeInTheDocument()
  })

  it('renders the empty-state hint when zero collections are returned', async () => {
    vi.mocked(listPageTree).mockResolvedValue([])
    render(<CollectionListPicker value={undefined} onSelect={() => {}} />)
    await waitFor(() => {
      expect(screen.getByTestId('collection-list-empty')).toBeInTheDocument()
    })
  })
})
