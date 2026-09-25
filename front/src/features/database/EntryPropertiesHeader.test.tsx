import { render, screen, fireEvent, waitFor } from '@testing-library/react'
import { describe, it, expect, vi, beforeEach } from 'vitest'
import axe from 'axe-core'
import { EntryPropertiesHeader } from './EntryPropertiesHeader'
import type { Block } from '@/lib/types'

vi.mock('@/lib/api', () => ({
  updateEntryValues: vi.fn(),
}))

vi.mock('@/lib/useBlockChangeSubscription', () => ({
  useBlockChangeSubscription: vi.fn(),
}))

import { updateEntryValues } from '@/lib/api'

function makeEntry(values: Record<string, unknown> = {}): Block {
  return {
    id: 'entry-1',
    type: 'page',
    parentId: 'collection-1',
    sortOrder: 0,
    version: 1,
    properties: { title: 'Rent', values },
    encryptionTier: 4,
    alive: true,
    createdBy: null,
    updatedBy: null,
    createdAt: '2026-04-13T00:00:00Z',
    updatedAt: '2026-04-13T00:00:00Z',
  }
}

function makeParent(schema: Array<Record<string, unknown>>): Block {
  return {
    id: 'collection-1',
    type: 'collection',
    parentId: null,
    sortOrder: 0,
    version: 1,
    properties: { title: 'Bills', schema },
    encryptionTier: 4,
    alive: true,
    createdBy: null,
    updatedBy: null,
    createdAt: '2026-04-13T00:00:00Z',
    updatedAt: '2026-04-13T00:00:00Z',
  }
}

beforeEach(() => {
  vi.mocked(updateEntryValues).mockReset()
})

describe('EntryPropertiesHeader', () => {
  it('renders one dt/dd pair per non-Title schema property', () => {
    const parent = makeParent([
      { name: 'Title', type: 'text' },
      { name: 'Amount', type: 'number' },
      { name: 'Paid', type: 'boolean' },
    ])
    const entry = makeEntry({ Amount: 1200, Paid: true })
    render(
      <EntryPropertiesHeader entry={entry} parent={parent} onEntryUpdated={vi.fn()} />,
    )

    expect(screen.getByText('Amount')).toBeInTheDocument()
    expect(screen.getByText('Paid')).toBeInTheDocument()
    // Title is excluded (it's the page H1).
    expect(screen.queryByText('Title')).toBeNull()
  })

  it('renders nothing when the schema has only the Title column', () => {
    const parent = makeParent([{ name: 'Title', type: 'text' }])
    const entry = makeEntry({})
    const { container } = render(
      <EntryPropertiesHeader entry={entry} parent={parent} onEntryUpdated={vi.fn()} />,
    )
    expect(container).toBeEmptyDOMElement()
  })

  it('commits cell edits via updateEntryValues and forwards the updated block', async () => {
    const parent = makeParent([
      { name: 'Title', type: 'text' },
      { name: 'Amount', type: 'number' },
    ])
    const entry = makeEntry({ Amount: 1200 })
    const onEntryUpdated = vi.fn()
    const updated: Block = {
      ...entry,
      properties: { title: 'Rent', values: { Amount: 1500 } },
    }
    vi.mocked(updateEntryValues).mockResolvedValue(updated)

    render(
      <EntryPropertiesHeader
        entry={entry}
        parent={parent}
        onEntryUpdated={onEntryUpdated}
      />,
    )

    fireEvent.click(
      screen.getByRole('button', { name: 'Amount for entry Rent' }),
    )
    const input = (await screen.findByLabelText(
      'Amount for entry Rent',
    )) as HTMLInputElement
    fireEvent.change(input, { target: { value: '1500' } })
    fireEvent.keyDown(input, { key: 'Enter' })

    await waitFor(() =>
      expect(updateEntryValues).toHaveBeenCalledWith(entry.id, { Amount: 1500 }),
    )
    await waitFor(() => expect(onEntryUpdated).toHaveBeenCalledWith(updated))
  })

  it('passes axe-core with mixed property types', async () => {
    const parent = makeParent([
      { name: 'Title', type: 'text' },
      { name: 'Amount', type: 'number' },
      { name: 'Paid', type: 'boolean' },
      { name: 'Due Date', type: 'date', semanticTags: ['is-deadline'] },
    ])
    const entry = makeEntry({
      Amount: 1200,
      Paid: false,
      'Due Date': '2026-05-01T00:00:00Z',
    })
    const { container } = render(
      <EntryPropertiesHeader entry={entry} parent={parent} onEntryUpdated={vi.fn()} />,
    )
    const results = await axe.run(container)
    expect(results.violations).toEqual([])
  })
})
