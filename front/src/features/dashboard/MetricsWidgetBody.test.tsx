import { afterEach, describe, expect, it, vi } from 'vitest'
import { act, render, screen, waitFor } from '@testing-library/react'
import { i18n } from '@/i18n'
import type { Block, WidgetLayoutEntry } from '@/lib/types'
import type { BlockChangeEvent } from '@/lib/useBlockChangeSubscription'

let lastChangeCallback: ((event: BlockChangeEvent) => void) | null = null
vi.mock('@/lib/useBlockChangeSubscription', () => ({
  useBlockChangeSubscription: (cb: (event: BlockChangeEvent) => void) => {
    lastChangeCallback = cb
  },
}))

vi.mock('@/lib/api', () => ({
  listFilteredCollectionEntries: vi.fn(),
  // apiErrorMessage checks `instanceof ApiError`; the mock must export it.
  ApiError: class ApiError extends Error {
    code?: string
  },
}))

import { listFilteredCollectionEntries } from '@/lib/api'
import { MetricsWidgetBody } from './MetricsWidgetBody'

afterEach(async () => {
  vi.clearAllMocks()
  lastChangeCallback = null
  await act(() => i18n.changeLanguage('en'))
})

const collection: Block = {
  id: 'coll-1',
  type: 'collection',
  parentId: null,
  sortOrder: 0,
  version: 1,
  properties: { title: 'Invoices' },
  alive: true,
  createdBy: null,
  updatedBy: null,
  createdAt: '',
  updatedAt: '',
}

function metricsEntry(over?: Partial<WidgetLayoutEntry>): WidgetLayoutEntry {
  return {
    id: 'w-met',
    type: 'metrics',
    dataSourceId: 'coll-1',
    x: 0,
    y: 0,
    w: 1,
    h: 2,
    config: { aggregate: 'count', property: null },
    ...over,
  }
}

function makeRow(id: string, values: Record<string, unknown>): Block {
  return {
    id,
    type: 'page',
    parentId: 'coll-1',
    sortOrder: 0,
    version: 1,
    properties: { title: id, values },
    alive: true,
    createdBy: null,
    updatedBy: null,
    createdAt: '',
    updatedAt: '',
  }
}

describe('MetricsWidgetBody (Story 3.3)', () => {
  it('count aggregate renders entries.length', async () => {
    vi.mocked(listFilteredCollectionEntries).mockResolvedValue([
      makeRow('a', {}),
      makeRow('b', {}),
      makeRow('c', {}),
    ])
    render(<MetricsWidgetBody entry={metricsEntry()} dataSource={collection} />)
    expect(await screen.findByText('3')).toBeInTheDocument()
    expect(screen.getByText(/count of entries/i)).toBeInTheDocument()
  })

  it('sum aggregate sums the property column, skipping null cells', async () => {
    vi.mocked(listFilteredCollectionEntries).mockResolvedValue([
      makeRow('a', { Amount: 10 }),
      makeRow('b', { Amount: 20 }),
      makeRow('c', { Amount: null }),
      makeRow('d', { Amount: 'oops' }),
      makeRow('e', { Amount: 30 }),
    ])
    render(
      <MetricsWidgetBody
        entry={metricsEntry({ config: { aggregate: 'sum', property: 'Amount' } })}
        dataSource={collection}
      />,
    )
    expect(await screen.findByText('60')).toBeInTheDocument()
    expect(screen.getByText(/sum of amount/i)).toBeInTheDocument()
  })

  it('avg aggregate divides by contributing-row count, not total', async () => {
    vi.mocked(listFilteredCollectionEntries).mockResolvedValue([
      makeRow('a', { Amount: 10 }),
      makeRow('b', { Amount: 20 }),
      makeRow('c', { Amount: null }),
    ])
    render(
      <MetricsWidgetBody
        entry={metricsEntry({ config: { aggregate: 'avg', property: 'Amount' } })}
        dataSource={collection}
      />,
    )
    expect(await screen.findByText('15')).toBeInTheDocument()
  })

  it('min / max return the right extreme', async () => {
    vi.mocked(listFilteredCollectionEntries).mockResolvedValue([
      makeRow('a', { Amount: 7 }),
      makeRow('b', { Amount: 30 }),
      makeRow('c', { Amount: 12 }),
    ])
    const { rerender } = render(
      <MetricsWidgetBody
        entry={metricsEntry({ config: { aggregate: 'min', property: 'Amount' } })}
        dataSource={collection}
      />,
    )
    expect(await screen.findByText('7')).toBeInTheDocument()
    rerender(
      <MetricsWidgetBody
        entry={metricsEntry({ config: { aggregate: 'max', property: 'Amount' } })}
        dataSource={collection}
      />,
    )
    await waitFor(() => expect(screen.getByText('30')).toBeInTheDocument())
  })

  it('formats numbers in French when French is on screen (≥ 1 000 uses a thin space)', async () => {
    await act(() => i18n.changeLanguage('fr'))
    vi.mocked(listFilteredCollectionEntries).mockResolvedValue([
      makeRow('a', { Amount: 1234567 }),
    ])
    render(
      <MetricsWidgetBody
        entry={metricsEntry({ config: { aggregate: 'sum', property: 'Amount' } })}
        dataSource={collection}
      />,
    )
    // Intl on JSC outputs e.g. "1 234 567" (NBSP / NNBSP) — assert
    // the digits land in order and there is a thousands separator
    // somewhere between them.
    const num = await screen.findByText(/1\s?234\s?567/u)
    expect(num).toBeInTheDocument()
    expect(screen.getByText('Somme : Amount')).toBeInTheDocument()
  })

  it('formats numbers in English when English is on screen', async () => {
    vi.mocked(listFilteredCollectionEntries).mockResolvedValue([
      makeRow('a', { Amount: 1234567 }),
    ])
    render(
      <MetricsWidgetBody
        entry={metricsEntry({ config: { aggregate: 'sum', property: 'Amount' } })}
        dataSource={collection}
      />,
    )
    expect(await screen.findByText('1,234,567')).toBeInTheDocument()
  })

  it('computes on every entry, however many there are', async () => {
    const rows = Array.from({ length: 1500 }, (_, i) => makeRow(`p${i}`, { Amount: i < 1000 ? 1 : -1 }))
    vi.mocked(listFilteredCollectionEntries).mockResolvedValue(rows)
    const { rerender } = render(
      <MetricsWidgetBody
        entry={metricsEntry({ config: { aggregate: 'sum', property: 'Amount' } })}
        dataSource={collection}
      />,
    )
    expect(await screen.findByText('500')).toBeInTheDocument()
    rerender(<MetricsWidgetBody entry={metricsEntry()} dataSource={collection} />)
    expect(await screen.findByText('1,500')).toBeInTheDocument()
  })

  it('refetches and recomputes on a realtime UPDATE event for the source collection', async () => {
    vi.mocked(listFilteredCollectionEntries).mockResolvedValueOnce([makeRow('a', {})])
    render(<MetricsWidgetBody entry={metricsEntry()} dataSource={collection} />)
    await screen.findByText('1')
    vi.mocked(listFilteredCollectionEntries).mockResolvedValueOnce([
      makeRow('a', {}),
      makeRow('b', {}),
    ])
    lastChangeCallback?.({
      id: 'a',
      eventType: 'UPDATE',
      blockType: 'page',
      parentId: 'coll-1',
      collectionId: 'coll-1',
    })
    await waitFor(() => expect(screen.getByText('2')).toBeInTheDocument())
  })

  it('says what this month added, for a count or a sum only', async () => {
    const at = (monthsAgo: number) => {
      const now = new Date()
      return new Date(now.getFullYear(), now.getMonth() - monthsAgo, 1, 12).toISOString()
    }
    vi.mocked(listFilteredCollectionEntries).mockResolvedValue([
      { ...makeRow('a', { Amount: 100 }), createdAt: at(8) },
      { ...makeRow('b', { Amount: 20 }), createdAt: at(1) },
      { ...makeRow('c', { Amount: 7 }), createdAt: at(0) },
    ])
    const figure = (aggregate: string) => (
      <MetricsWidgetBody
        entry={metricsEntry({ config: { aggregate, property: 'Amount' } })}
        dataSource={collection}
      />
    )
    const { rerender } = render(figure('sum'))
    expect(await screen.findByText('127')).toBeInTheDocument()
    expect(screen.getByText('+7 this month')).toBeInTheDocument()
    expect(screen.getByRole('img', { name: / 20, \S+ 7$/ })).toBeInTheDocument()
    rerender(figure('max'))
    expect(await screen.findByText('100')).toBeInTheDocument()
    expect(screen.queryByText(/this month/)).toBeNull()
    expect(screen.queryByRole('img')).toBeNull()
  })

  it('says how many protected values it could not count', async () => {
    const sealed = { v: 1, level: 'secret', redacted: true }
    vi.mocked(listFilteredCollectionEntries).mockResolvedValue([
      makeRow('a', { Amount: 10 }),
      makeRow('b', { Amount: sealed }),
      makeRow('c', { Amount: { ...sealed, preview: 5 } }),
    ])
    render(
      <MetricsWidgetBody
        entry={metricsEntry({ config: { aggregate: 'sum', property: 'Amount' } })}
        dataSource={collection}
      />,
    )
    expect(await screen.findByText('15')).toBeInTheDocument()
    expect(screen.getByText('1 protected value not counted')).toBeInTheDocument()
  })

  it('renders the database-not-found state when dataSource is null', () => {
    render(<MetricsWidgetBody entry={metricsEntry()} dataSource={null} />)
    expect(screen.getByText(/database not found/i)).toBeInTheDocument()
    expect(listFilteredCollectionEntries).not.toHaveBeenCalled()
  })
})
