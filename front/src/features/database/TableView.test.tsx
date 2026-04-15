import { render, screen } from '@testing-library/react'
import { describe, it, expect, vi } from 'vitest'
import axe from 'axe-core'
import { TableView } from './TableView'
import type { Block } from '@/lib/types'

vi.mock('@/lib/api', () => ({
  addProperty: vi.fn(),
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
})
