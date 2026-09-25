import { describe, it, expect } from 'vitest'
import { pickPreviews } from './cardPreviews'
import type { Block, Property } from '@/lib/types'

const property = (name: string, type: Property['type']): Property => ({
  name,
  type,
  semanticTags: [],
  decorators: [],
  behavioralTags: [],
  options: [],
})

const SCHEMA: Property[] = [
  property('Title', 'text'),
  property('Status', 'select'),
  property('Amount', 'number'),
  property('Notes', 'text'),
  property('Computed', 'formula'),
  property('Total', 'rollup'),
  property('External', 'api-embed'),
]

function entry(values: Record<string, unknown>): Block {
  return {
    id: 'e1',
    type: 'page',
    parentId: 'c1',
    sortOrder: 0,
    version: 1,
    properties: { title: 'whatever', values },
    encryptionTier: 4,
    alive: true,
    createdBy: null,
    updatedBy: null,
    createdAt: '2026-04-25T00:00:00Z',
    updatedAt: '2026-04-25T00:00:00Z',
  }
}

describe('pickPreviews', () => {
  it('skips the title property even when it has a value', () => {
    const result = pickPreviews(entry({ Title: 'X', Status: 'Open' }), SCHEMA)
    expect(result.map((p) => p.property.name)).toEqual(['Status'])
  })

  it('respects schema order, capped at 3 by default', () => {
    const result = pickPreviews(
      entry({ Status: 'Open', Amount: 5, Notes: 'hi' }),
      SCHEMA,
    )
    expect(result.map((p) => p.property.name)).toEqual(['Status', 'Amount', 'Notes'])
  })

  it('shows computed values but skips api-embed and failed computations', () => {
    const result = pickPreviews(
      entry({ Computed: { error: 'bad' }, Total: 10, External: 'foo', Status: 'Open' }),
      SCHEMA,
      { cap: 5 },
    )
    expect(result.map((p) => p.property.name)).toEqual(['Status', 'Total'])
  })

  it('skips null and empty-string values', () => {
    const result = pickPreviews(
      entry({ Status: '', Amount: null, Notes: 'visible' }),
      SCHEMA,
    )
    expect(result.map((p) => p.property.name)).toEqual(['Notes'])
  })

  it('honours excludeProperty (Kanban excludes its group axis)', () => {
    const result = pickPreviews(
      entry({ Status: 'Open', Amount: 5, Notes: 'hi' }),
      SCHEMA,
      { excludeProperty: property('Status', 'select') },
    )
    expect(result.map((p) => p.property.name)).toEqual(['Amount', 'Notes'])
  })

  it('honours a custom cap', () => {
    const result = pickPreviews(
      entry({ Status: 'Open', Amount: 5, Notes: 'hi' }),
      SCHEMA,
      { cap: 1 },
    )
    expect(result.map((p) => p.property.name)).toEqual(['Status'])
  })

  it('returns an empty list when entry.properties.values is missing', () => {
    const e: Block = {
      ...entry({}),
      properties: { title: 'no values key' },
    }
    expect(pickPreviews(e, SCHEMA)).toEqual([])
  })
})
