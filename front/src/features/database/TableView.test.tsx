import { render, screen, fireEvent } from '@testing-library/react'
import { describe, it, expect, vi } from 'vitest'
import axe from 'axe-core'
import { TableView } from './TableView'
import type { Block } from '@/lib/types'

vi.mock('@/lib/api', () => ({
  addProperty: vi.fn(),
  updatePropertyTags: vi.fn(),
}))

function makeCollection(schema: { name: string; type: string }[]): Block {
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

describe('TableView', () => {
  it('renders the database title from properties.title', () => {
    const collection = makeCollection([{ name: 'Title', type: 'text' }])
    render(<TableView collection={collection} onCollectionUpdated={vi.fn()} />)
    expect(screen.getByRole('heading', { level: 1 })).toHaveTextContent('My Database')
  })

  it('falls back to "Untitled database" when no title set', () => {
    const collection = makeCollection([{ name: 'Title', type: 'text' }])
    delete collection.properties.title
    render(<TableView collection={collection} onCollectionUpdated={vi.fn()} />)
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
    render(<TableView collection={collection} onCollectionUpdated={vi.fn()} />)

    expect(screen.getByRole('columnheader', { name: 'Title' })).toBeInTheDocument()
    expect(screen.getByRole('columnheader', { name: 'Amount' })).toBeInTheDocument()
    expect(screen.getByRole('columnheader', { name: 'Due Date' })).toBeInTheDocument()
    // Add-property is a toolbar button outside <th>, not inside a column header.
    expect(screen.getByRole('button', { name: 'Add property' })).toBeInTheDocument()
    expect(screen.queryByRole('columnheader', { name: /add property/i })).toBeNull()
  })

  it('renders a "+ New" placeholder row with the spec-compliant title attribute', () => {
    const collection = makeCollection([{ name: 'Title', type: 'text' }])
    render(<TableView collection={collection} onCollectionUpdated={vi.fn()} />)
    const newRow = screen.getByRole('button', { name: '+ New' })
    expect(newRow).toBeInTheDocument()
    expect(newRow).toHaveAttribute('title', 'Coming in Story 2.3')
  })

  it('surfaces an error UI when properties.schema is malformed', () => {
    const collection = makeCollection([{ name: 'Title', type: 'text' }])
    // Simulate a backend regression returning an object instead of an array.
    ;(collection.properties as Record<string, unknown>).schema = { broken: true }
    render(<TableView collection={collection} onCollectionUpdated={vi.fn()} />)
    expect(screen.getByRole('alert')).toHaveTextContent(/malformed/i)
  })

  it('passes axe-core accessibility check', async () => {
    const collection = makeCollection([
      { name: 'Title', type: 'text' },
      { name: 'Amount', type: 'number' },
    ])
    const { container } = render(
      <TableView collection={collection} onCollectionUpdated={vi.fn()} />,
    )
    const results = await axe.run(container)
    expect(results.violations).toEqual([])
  })

  // ---------------------------------------------------------------------
  // Story 2.2 — column-header edit affordance + semantic-tag indicator
  // ---------------------------------------------------------------------

  it('untagged column header has a bare "Edit property X" accessible name', () => {
    const collection = makeCollection([{ name: 'Title', type: 'text' }])
    render(<TableView collection={collection} onCollectionUpdated={vi.fn()} />)
    // AC8 negative: when no tags are present, the indicator must be absent
    // and the accessible name carries NO "marked as" suffix.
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
    render(<TableView collection={collection} onCollectionUpdated={vi.fn()} />)
    // The button's accessible name includes the human-readable label,
    // NOT the raw `is-deadline` identifier.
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
    render(<TableView collection={collection} onCollectionUpdated={vi.fn()} />)
    const button = screen.getByRole('button', {
      name: 'Edit property Due Date - marked as Deadline',
    })
    fireEvent.click(button)

    // The edit-mode editor is rendered inside the popover portal.
    // Verify the name input is pre-filled with "Due Date" — which is a
    // stronger signal than just "popover opened" because it also proves
    // `editingProperty` was threaded through correctly.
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
      <TableView collection={collection} onCollectionUpdated={vi.fn()} />,
    )
    const results = await axe.run(container)
    expect(results.violations).toEqual([])
  })
})
