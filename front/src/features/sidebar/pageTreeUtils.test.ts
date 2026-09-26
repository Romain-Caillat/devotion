import { describe, it, expect } from 'vitest'
import { buildTree, isDescendantOf, rootedSubset } from './pageTreeUtils'
import { makePage } from '@/test-fixtures'

describe('buildTree', () => {
  it('returns an empty array for no pages', () => {
    expect(buildTree([])).toEqual([])
  })

  it('returns a flat list of roots when no pages have parents', () => {
    const pages = [makePage('a', 'A'), makePage('b', 'B')]
    const tree = buildTree(pages)
    expect(tree).toHaveLength(2)
    expect(tree[0].page.id).toBe('a')
    expect(tree[1].page.id).toBe('b')
    expect(tree[0].children).toEqual([])
  })

  it('nests children under their parents', () => {
    const pages = [
      makePage('root', 'Root'),
      makePage('c1', 'Child 1', 'root'),
      makePage('c2', 'Child 2', 'root'),
    ]
    const tree = buildTree(pages)
    expect(tree).toHaveLength(1)
    expect(tree[0].children).toHaveLength(2)
    expect(tree[0].children.map((n) => n.page.id)).toEqual(['c1', 'c2'])
  })

  it('promotes orphans (parent not in list) to root level', () => {
    const pages = [makePage('a', 'A', 'missing-parent')]
    const tree = buildTree(pages)
    expect(tree).toHaveLength(1)
    expect(tree[0].page.id).toBe('a')
  })

  it('handles multi-level nesting', () => {
    const pages = [
      makePage('gp', 'Grandparent'),
      makePage('p', 'Parent', 'gp'),
      makePage('c', 'Child', 'p'),
    ]
    const tree = buildTree(pages)
    expect(tree).toHaveLength(1)
    expect(tree[0].children).toHaveLength(1)
    expect(tree[0].children[0].children).toHaveLength(1)
    expect(tree[0].children[0].children[0].page.id).toBe('c')
  })
})

describe('isDescendantOf', () => {
  const pages = [
    makePage('gp', 'Grandparent'),
    makePage('p', 'Parent', 'gp'),
    makePage('c', 'Child', 'p'),
    makePage('other', 'Other'),
  ]

  it('returns true when ancestor is directly in the parent chain', () => {
    expect(isDescendantOf('c', 'p', pages)).toBe(true)
    expect(isDescendantOf('p', 'gp', pages)).toBe(true)
  })

  it('returns true for transitive ancestors', () => {
    expect(isDescendantOf('c', 'gp', pages)).toBe(true)
  })

  it('returns false when the two nodes are unrelated', () => {
    expect(isDescendantOf('c', 'other', pages)).toBe(false)
  })

  it('returns false for the node itself (strict descendant)', () => {
    expect(isDescendantOf('c', 'c', pages)).toBe(false)
  })
})

describe('rootedSubset', () => {
  it('keeps only blocks whose parent chain reaches the top level', () => {
    // The grandchild arrived before its parent: it waits.
    const pages = [makePage('root', 'Root'), makePage('gc', 'GC', 'child'), makePage('x', 'X', 'root')]
    expect(rootedSubset(pages).map((p) => p.id)).toEqual(['root', 'x'])
    const later = [...pages, makePage('child', 'Child', 'root')]
    expect(rootedSubset(later).map((p) => p.id).sort()).toEqual(['child', 'gc', 'root', 'x'])
  })

  it('terminates on a parent cycle and drops it', () => {
    const pages = [makePage('a', 'A', 'b'), makePage('b', 'B', 'a'), makePage('r', 'R')]
    expect(rootedSubset(pages).map((p) => p.id)).toEqual(['r'])
  })
})
