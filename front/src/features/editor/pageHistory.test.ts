import { describe, expect, it } from 'vitest'
import {
  contentLines,
  diffLines,
  restorableColumnNames,
  valueChanges,
  valuesRestorePatch,
} from './pageHistory'
import type { Property } from '@/lib/types'

const p = (text: string) => ({ type: 'p', children: [{ text }] })

describe('page history diff', () => {
  it('shows a deleted paragraph as removed and keeps the rest', () => {
    const before = contentLines([p('Intro'), p('Gone'), p('Outro')])
    const after = contentLines([p('Intro'), p('Outro')])
    expect(diffLines(before, after)).toEqual([
      { kind: 'same', text: 'Intro' },
      { kind: 'removed', text: 'Gone' },
      { kind: 'same', text: 'Outro' },
    ])
  })

  it('shows an edited paragraph as the old line removed, then the new one', () => {
    expect(diffLines(['a', 'b'], ['a', 'c'])).toEqual([
      { kind: 'same', text: 'a' },
      { kind: 'removed', text: 'b' },
      { kind: 'added', text: 'c' },
    ])
  })

  it('gives textless blocks a line so removing them is visible', () => {
    expect(contentLines([p('x'), { type: 'img', url: 'u', children: [{ text: '' }] }, p('')])).toEqual([
      'x',
      '[Image]',
    ])
    // databases/embed-linked-views — removing a linked view shows too.
    expect(contentLines([{ type: 'linked_view', linkedViewId: 'lv', children: [{ text: '' }] }])).toEqual([
      '[Linked view]',
    ])
  })

  it('lists entry values that changed', () => {
    expect(valueChanges({ Status: 'Todo', Note: 'n' }, { Status: 'Done', Note: 'n' })).toEqual([
      { name: 'Status', before: 'Todo', after: 'Done' },
    ])
  })
})

describe('values restore patch', () => {
  it('sets changed cells back, clears cells that were empty, skips deleted properties', () => {
    const patch = valuesRestorePatch(
      { Status: 'Done', Added: 'later', Same: 1 },
      { Status: 'Todo', Same: 1, Removed: 'old' },
      ['Status', 'Added', 'Same'],
    )
    expect(patch).toEqual({ Status: 'Todo', Added: null })
  })

  it('leaves a cell protected since then protected', () => {
    const envelope = { v: 1, level: 'secret', alg: 'A256GCM', kv: 1, iv: 'AAAAAAAAAAAAAAAA', ct: 'Y2lwaGVy' }
    const patch = valuesRestorePatch({ IBAN: envelope, Status: 'Done' }, { IBAN: 'FR76', Status: 'Todo' }, ['IBAN', 'Status'])
    expect(patch).toEqual({ Status: 'Todo' })
  })
})

describe('restoring an entry with computed columns', () => {
  it('never writes a formula or rollup cell, whatever the current row shows', () => {
    const schema: Property[] = [
      { name: 'Title', type: 'text' },
      { name: 'Amount', type: 'number' },
      { name: 'With tax', type: 'formula', formula: 'prop("Amount") * 1.2' },
      { name: 'Tasks', type: 'rollup' },
    ]
    const names = restorableColumnNames(schema)
    expect(names).toEqual(['Title', 'Amount'])
    // The live row carries computed values; the stored version has none.
    const patch = valuesRestorePatch(
      { Amount: 20, 'With tax': 24, Tasks: 3 },
      { Amount: 10 },
      names,
    )
    expect(patch).toEqual({ Amount: 10 })
  })
})
