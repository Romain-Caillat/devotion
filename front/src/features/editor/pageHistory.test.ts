import { describe, expect, it } from 'vitest'
import { contentLines, diffLines, valueChanges, valuesRestorePatch } from './pageHistory'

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
})
