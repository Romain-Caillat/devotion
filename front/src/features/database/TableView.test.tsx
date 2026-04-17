import { render, screen, fireEvent, waitFor } from '@testing-library/react'
import { describe, it, expect, vi, beforeEach } from 'vitest'
import axe from 'axe-core'
import { MemoryRouter } from 'react-router'
import { TableView } from './TableView'
import type { Block } from '@/lib/types'

vi.mock('@/lib/api', () => ({
  addProperty: vi.fn(),
  updatePropertyTags: vi.fn(),
  createEntry: vi.fn(),
  updateEntryValues: vi.fn(),
  listCollectionEntries: vi.fn(async () => []),
  updateBlock: vi.fn(),
}))

// Stub the realtime subscription hook — Story 2.3 TableView uses it for
// refetch-on-blockChanged, but tests don't run a live urql client.
vi.mock('@/lib/useBlockChangeSubscription', () => ({
  useBlockChangeSubscription: vi.fn(),
}))

import {
  createEntry,
  listCollectionEntries,
  updateEntryValues,
} from '@/lib/api'

function withRouter(ui: React.ReactElement) {
  return <MemoryRouter>{ui}</MemoryRouter>
}

function makeCollection(schema: { name: string; type: string; [k: string]: unknown }[]): Block {
  return {
    id: 'collection-uuid-1',
    type: 'collection',
    parentId: null,
    sortOrder: 0,
    version: 1,
    properties: { title: 'My Database', schema },
    encryptionTier: 4,
    alive: true,
    createdBy: null,
    updatedBy: null,
    createdAt: '2026-04-13T00:00:00Z',
    updatedAt: '2026-04-13T00:00:00Z',
  }
}

function makeEntry(id: string, title: string, values: Record<string, unknown> = {}): Block {
  return {
    id,
    type: 'page',
    parentId: 'collection-uuid-1',
    sortOrder: 0,
    version: 1,
    properties: { title, values },
    encryptionTier: 4,
    alive: true,
    createdBy: null,
    updatedBy: null,
    createdAt: '2026-04-13T00:00:00Z',
    updatedAt: '2026-04-13T00:00:00Z',
  }
}

beforeEach(() => {
  vi.mocked(listCollectionEntries).mockResolvedValue([])
  vi.mocked(createEntry).mockReset()
  vi.mocked(updateEntryValues).mockReset()
})

describe('TableView', () => {
  it('renders the database title from properties.title', () => {
    const collection = makeCollection([{ name: 'Title', type: 'text' }])
    render(withRouter(<TableView collection={collection} onCollectionUpdated={vi.fn()} />))
    expect(screen.getByRole('heading', { level: 1 })).toHaveTextContent('My Database')
  })

  it('falls back to "Untitled database" when no title set', () => {
    const collection = makeCollection([{ name: 'Title', type: 'text' }])
    delete collection.properties.title
    render(withRouter(<TableView collection={collection} onCollectionUpdated={vi.fn()} />))
    expect(screen.getByRole('heading', { level: 1 })).toHaveTextContent(
      'Untitled database',
    )
  })

  it('renders one column per schema entry plus the add-property toolbar button', () => {
    const collection = makeCollection([
      { name: 'Title', type: 'text' },
      { name: 'Amount', type: 'number' },
      { name: 'Due Date', type: 'date' },
    ])
    render(withRouter(<TableView collection={collection} onCollectionUpdated={vi.fn()} />))

    expect(screen.getByRole('columnheader', { name: 'Title' })).toBeInTheDocument()
    expect(screen.getByRole('columnheader', { name: 'Amount' })).toBeInTheDocument()
    expect(screen.getByRole('columnheader', { name: 'Due Date' })).toBeInTheDocument()
    // Add-property is a toolbar button outside <th>, not inside a column header.
    expect(screen.getByRole('button', { name: 'Add property' })).toBeInTheDocument()
    expect(screen.queryByRole('columnheader', { name: /add property/i })).toBeNull()
  })

  it('renders a "+ New" placeholder row that opens the inline new-row editor', async () => {
    const collection = makeCollection([{ name: 'Title', type: 'text' }])
    render(withRouter(<TableView collection={collection} onCollectionUpdated={vi.fn()} />))
    // Wait for entries fetch to settle.
    await waitFor(() => expect(listCollectionEntries).toHaveBeenCalled())
    const newRow = screen.getByRole('button', { name: 'Create new entry' })
    expect(newRow).toBeInTheDocument()
    expect(newRow).toHaveTextContent('+ New')
  })

  it('surfaces an error UI when properties.schema is malformed', () => {
    const collection = makeCollection([{ name: 'Title', type: 'text' }])
    // Simulate a backend regression returning an object instead of an array.
    ;(collection.properties as Record<string, unknown>).schema = { broken: true }
    render(withRouter(<TableView collection={collection} onCollectionUpdated={vi.fn()} />))
    expect(screen.getByRole('alert')).toHaveTextContent(/malformed/i)
  })

  it('passes axe-core accessibility check', async () => {
    const collection = makeCollection([
      { name: 'Title', type: 'text' },
      { name: 'Amount', type: 'number' },
    ])
    const { container } = render(
      withRouter(<TableView collection={collection} onCollectionUpdated={vi.fn()} />),
    )
    await waitFor(() => expect(listCollectionEntries).toHaveBeenCalled())
    const results = await axe.run(container)
    expect(results.violations).toEqual([])
  })

  // ---------------------------------------------------------------------
  // Story 2.2 — column-header edit affordance + semantic-tag indicator
  // ---------------------------------------------------------------------

  it('untagged column header has a bare "Edit property X" accessible name', () => {
    const collection = makeCollection([{ name: 'Title', type: 'text' }])
    render(withRouter(<TableView collection={collection} onCollectionUpdated={vi.fn()} />))
    const button = screen.getByRole('button', { name: 'Edit property Title' })
    expect(button).toBeInTheDocument()
  })

  it('tagged column header surfaces the semantic tags in the accessible name', () => {
    const collection: Block = {
      ...makeCollection([]),
      properties: {
        schema: [
          { name: 'Title', type: 'text' },
          {
            name: 'Due Date',
            type: 'date',
            semanticTags: ['is-deadline'],
          },
        ],
      },
    }
    render(withRouter(<TableView collection={collection} onCollectionUpdated={vi.fn()} />))
    expect(
      screen.getByRole('button', {
        name: 'Edit property Due Date - marked as Deadline',
      }),
    ).toBeInTheDocument()
  })

  it('opens the edit-mode PropertyEditor when a column header button is clicked', async () => {
    const collection: Block = {
      ...makeCollection([]),
      properties: {
        schema: [
          { name: 'Title', type: 'text' },
          {
            name: 'Due Date',
            type: 'date',
            semanticTags: ['is-deadline'],
          },
        ],
      },
    }
    render(withRouter(<TableView collection={collection} onCollectionUpdated={vi.fn()} />))
    const button = screen.getByRole('button', {
      name: 'Edit property Due Date - marked as Deadline',
    })
    fireEvent.click(button)
    const nameInput = (await screen.findByPlaceholderText(
      'Property name',
    )) as HTMLInputElement
    expect(nameInput.value).toBe('Due Date')
    expect(nameInput.readOnly).toBe(true)
  })

  it('mixed tagged/untagged schema passes axe-core', async () => {
    const collection: Block = {
      ...makeCollection([]),
      properties: {
        schema: [
          { name: 'Title', type: 'text' },
          {
            name: 'Amount',
            type: 'number',
            semanticTags: ['is-amount'],
            behavioralTags: ['required'],
          },
        ],
      },
    }
    const { container } = render(
      withRouter(<TableView collection={collection} onCollectionUpdated={vi.fn()} />),
    )
    await waitFor(() => expect(listCollectionEntries).toHaveBeenCalled())
    const results = await axe.run(container)
    expect(results.violations).toEqual([])
  })

  // ---------------------------------------------------------------------
  // Story 2.3 — entries rendering + inline new row + cell editing
  // ---------------------------------------------------------------------

  it('renders one row per entry returned by listCollectionEntries', async () => {
    const collection = makeCollection([
      { name: 'Title', type: 'text' },
      { name: 'Amount', type: 'number' },
    ])
    vi.mocked(listCollectionEntries).mockResolvedValue([
      makeEntry('e1', 'Rent', { Amount: 1200 }),
      makeEntry('e2', 'Internet', { Amount: 40 }),
    ])
    render(withRouter(<TableView collection={collection} onCollectionUpdated={vi.fn()} />))

    expect(
      await screen.findByRole('link', { name: 'Open entry Rent' }),
    ).toBeInTheDocument()
    expect(
      screen.getByRole('link', { name: 'Open entry Internet' }),
    ).toBeInTheDocument()
  })

  it('opens an inline new-row with a Title input when "+ New" is clicked', async () => {
    const collection = makeCollection([
      { name: 'Title', type: 'text' },
      { name: 'Amount', type: 'number' },
    ])
    render(withRouter(<TableView collection={collection} onCollectionUpdated={vi.fn()} />))

    await waitFor(() => expect(listCollectionEntries).toHaveBeenCalled())
    fireEvent.click(screen.getByRole('button', { name: 'Create new entry' }))

    const titleInput = await screen.findByLabelText('Title for new entry')
    expect(titleInput).toBeInTheDocument()
    expect(titleInput.tagName).toBe('INPUT')
  })

  it('commits the inline row via createEntry on Enter and re-opens a fresh row', async () => {
    const collection = makeCollection([
      { name: 'Title', type: 'text' },
      { name: 'Amount', type: 'number' },
    ])
    const newEntry = makeEntry('e-new', 'Rent', { Amount: 1200 })
    vi.mocked(createEntry).mockResolvedValue(newEntry)
    render(withRouter(<TableView collection={collection} onCollectionUpdated={vi.fn()} />))

    await waitFor(() => expect(listCollectionEntries).toHaveBeenCalled())
    fireEvent.click(screen.getByRole('button', { name: 'Create new entry' }))

    const titleInput = await screen.findByLabelText('Title for new entry')
    fireEvent.change(titleInput, { target: { value: 'Rent' } })
    fireEvent.keyDown(titleInput, { key: 'Enter' })

    await waitFor(() =>
      expect(createEntry).toHaveBeenCalledWith(collection.id, {
        title: 'Rent',
        values: undefined,
      }),
    )

    // After a successful create, a fresh inline row is re-offered (AC2).
    await waitFor(() =>
      expect(screen.getByLabelText('Title for new entry')).toBeInTheDocument(),
    )
  })

  it('surfaces cell-level edit commits via updateEntryValues', async () => {
    const collection = makeCollection([
      { name: 'Title', type: 'text' },
      { name: 'Amount', type: 'number' },
    ])
    const entry = makeEntry('e1', 'Rent', { Amount: 1200 })
    vi.mocked(listCollectionEntries).mockResolvedValue([entry])
    vi.mocked(updateEntryValues).mockResolvedValue({
      ...entry,
      properties: { title: 'Rent', values: { Amount: 1500 } },
    })
    render(withRouter(<TableView collection={collection} onCollectionUpdated={vi.fn()} />))

    const amountCell = await screen.findByRole('button', {
      name: 'Amount for entry Rent',
    })
    fireEvent.click(amountCell)

    const amountInput = await screen.findByLabelText('Amount for entry Rent')
    fireEvent.change(amountInput, { target: { value: '1500' } })
    fireEvent.keyDown(amountInput, { key: 'Enter' })

    await waitFor(() =>
      expect(updateEntryValues).toHaveBeenCalledWith(entry.id, { Amount: 1500 }),
    )
  })

  it('surfaces inline-row errors under the row when createEntry rejects', async () => {
    const collection = makeCollection([
      { name: 'Title', type: 'text' },
      { name: 'Amount', type: 'number' },
    ])
    vi.mocked(createEntry).mockRejectedValue(new Error("Invalid value for 'Amount': not finite"))
    render(withRouter(<TableView collection={collection} onCollectionUpdated={vi.fn()} />))

    await waitFor(() => expect(listCollectionEntries).toHaveBeenCalled())
    fireEvent.click(screen.getByRole('button', { name: 'Create new entry' }))
    const titleInput = await screen.findByLabelText('Title for new entry')
    fireEvent.change(titleInput, { target: { value: 'Bad' } })
    fireEvent.keyDown(titleInput, { key: 'Enter' })

    await waitFor(() =>
      expect(
        screen.getByText(/Invalid value for 'Amount': not finite/),
      ).toBeInTheDocument(),
    )
  })
})
