import { describe, it, expect, afterEach } from 'vitest'
import { overlayPending, pendingBlock, setPendingTitleSource } from './overlay'
import type { OutboxOp } from './outbox'
import type { Block } from '../types'

const entry = (id: string, values: Record<string, unknown> = {}): Block => ({
  id,
  type: 'page',
  parentId: 'c1',
  sortOrder: 0,
  version: 1,
  properties: { title: id, values },
  encryptionTier: 0,
  alive: true,
  createdBy: null,
  updatedBy: null,
  createdAt: '2026-09-01T00:00:00Z',
  updatedAt: '2026-09-01T00:00:00Z',
})

let seq = 0
const op = (o: Partial<OutboxOp> & Pick<OutboxOp, 'kind' | 'target'>): OutboxOp => ({
  seq: ++seq,
  opId: `o${seq}`,
  at: '2026-09-28T08:00:00Z',
  payload: {},
  state: 'pending',
  ...o,
})

afterEach(() => setPendingTitleSource(() => undefined))

describe('overlayPending', () => {
  it('lays queued creates, cells and trashes over a kept list of entries', () => {
    const data = { collectionEntries: [entry('e1', { Montant: 3 }), entry('e2')] }
    const ops = [
      op({ kind: 'setCells', target: 'e1', payload: { values: { Montant: 5 } } }),
      op({ kind: 'trash', target: 'e2' }),
      op({ kind: 'createEntry', target: 'e3', parent: 'c1', payload: { title: 'Nouvelle', values: { Montant: 1 } } }),
      op({ kind: 'createEntry', target: 'x9', parent: 'other', payload: {} }),
    ]
    const out = overlayPending(data, ops, { collectionId: 'c1' })
    expect(out.collectionEntries.map((b) => b.id)).toEqual(['e1', 'e3'])
    expect(out.collectionEntries[0].properties.values).toEqual({ Montant: 5 })
    expect(out.collectionEntries[1].properties).toMatchObject({ title: 'Nouvelle', values: { Montant: 1 } })
    // The kept answer itself is untouched.
    expect(data.collectionEntries[0].properties.values).toEqual({ Montant: 3 })
  })

  it('adds pages created offline to the tree, with the title typed since', () => {
    setPendingTitleSource((id) => (id === 'p2' ? 'Typed offline' : undefined))
    const out = overlayPending([entry('p1')], [op({ kind: 'createPage', target: 'p2' })], { tree: true })
    expect(out.map((b) => [b.id, b.properties.title])).toEqual([
      ['p1', 'p1'],
      ['p2', 'Typed offline'],
    ])
  })

  it('a page created offline opens from the outbox alone', () => {
    const ops = [op({ kind: 'createPage', target: 'p3', parent: 'p1' })]
    expect(pendingBlock('p3', ops)).toMatchObject({ id: 'p3', parentId: 'p1', alive: true })
    expect(pendingBlock('p4', ops)).toBeUndefined()
  })
})
