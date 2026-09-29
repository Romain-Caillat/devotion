import { describe, it, expect } from 'vitest'
import { MAX_TREE_INDENT_DEPTH, treeIndent } from './sidebarIndent'

describe('treeIndent', () => {
  it('adds one step per level on top of the base padding', () => {
    expect(treeIndent(0)).toBe('calc(var(--tree-step) * 0 + 4px)')
    expect(treeIndent(2)).toBe('calc(var(--tree-step) * 2 + 4px)')
  })

  it('stops indenting past the maximum depth', () => {
    expect(treeIndent(MAX_TREE_INDENT_DEPTH + 5)).toBe(treeIndent(MAX_TREE_INDENT_DEPTH))
  })

  it('accepts a custom offset for the guide position', () => {
    expect(treeIndent(1, 'var(--tree-guide)')).toBe(
      'calc(var(--tree-step) * 1 + var(--tree-guide))',
    )
  })
})
