import { render, screen, fireEvent, waitFor } from '@testing-library/react'
import { describe, it, expect, vi, beforeEach } from 'vitest'
import { TableFooter } from './TableFooter'
import type { Block, Property } from '@/lib/types'

vi.mock('@/lib/api', () => ({
  getCollectionTotals: vi.fn(),
  updatePropertyCalculation: vi.fn(),
}))

import { getCollectionTotals, updatePropertyCalculation } from '@/lib/api'

function collection(schema: Property[]): Block {
  return {
    id: 'expenses',
    type: 'collection',
    parentId: null,
    sortOrder: 0,
    version: 1,
    properties: { title: 'Expenses', schema },
    encryptionTier: 4,
    alive: true,
    createdBy: null,
    updatedBy: null,
    createdAt: '2026-09-01T00:00:00Z',
    updatedAt: '2026-09-01T00:00:00Z',
  }
}

function renderFooter(schema: Property[], onCollectionUpdated = vi.fn()) {
  render(
    <table>
      <TableFooter
        collection={collection(schema)}
        schema={schema}
        filters={[{ property: 'Amount', operator: 'gt', value: 0 }]}
        entries={[]}
        onCollectionUpdated={onCollectionUpdated}
      />
    </table>,
  )
  return onCollectionUpdated
}

describe('TableFooter', () => {
  beforeEach(() => vi.clearAllMocks())

  it('shows the server total of the filtered rows under its column', async () => {
    vi.mocked(getCollectionTotals).mockResolvedValue({ Amount: 1234.5 })
    renderFooter([
      { name: 'Title', type: 'text' },
      { name: 'Amount', type: 'number', total: 'sum' },
    ])
    expect(await screen.findByText((1234.5).toLocaleString())).toBeInTheDocument()
    expect(getCollectionTotals).toHaveBeenCalledWith('expenses', [
      { property: 'Amount', operator: 'gt', value: 0 },
    ])
  })

  it('does not query totals when no column asks for one', async () => {
    renderFooter([{ name: 'Amount', type: 'number' }])
    await new Promise((r) => setTimeout(r, 200))
    expect(getCollectionTotals).not.toHaveBeenCalled()
  })

  it('saves the total picked in the footer on the column', async () => {
    const updated = collection([{ name: 'Amount', type: 'number', total: 'average' }])
    vi.mocked(updatePropertyCalculation).mockResolvedValue(updated)
    const onCollectionUpdated = renderFooter([{ name: 'Amount', type: 'number' }])
    fireEvent.change(screen.getByLabelText('Total for Amount'), {
      target: { value: 'average' },
    })
    await waitFor(() =>
      expect(updatePropertyCalculation).toHaveBeenCalledWith('expenses', 'Amount', {
        total: 'average',
      }),
    )
    expect(onCollectionUpdated).toHaveBeenCalledWith(updated)
  })

  it('shows "Calculate" on touch, where there is no hover to reveal it', () => {
    renderFooter([{ name: 'Amount', type: 'number' }])
    expect(screen.getByText('Calculate')).toHaveClass(
      'opacity-0',
      'group-hover/total:opacity-100',
      'pointer-coarse:opacity-100',
    )
  })
})
