import type { Block } from '@/lib/types'

/**
 * Tree structure used by the sidebar to render a nested page hierarchy.
 * `children` is built from a flat list of blocks by matching `parentId`
 * against the parent `id`.
 */
export interface TreeNode {
  page: Block
  children: TreeNode[]
}

/**
 * Intent of an in-progress drag-drop gesture. `before` and `after` drop
 * as siblings of the target; `inside` re-parents under the target.
 */
export type DropIntent = 'before' | 'inside' | 'after'

/**
 * Build a nested tree from a flat list of blocks. Orphans (blocks whose
 * `parentId` does not resolve to another block in `pages`) are promoted
 * to root-level nodes so they stay reachable in the UI.
 *
 * Extracted from PageTree.tsx so the tree math is testable without
 * mounting a React component. See `pageTreeUtils.test.ts`.
 */
export function buildTree(pages: Block[]): TreeNode[] {
  const map = new Map<string, TreeNode>()
  const roots: TreeNode[] = []

  for (const page of pages) {
    map.set(page.id, { page, children: [] })
  }

  for (const page of pages) {
    const node = map.get(page.id)!
    if (page.parentId && map.has(page.parentId)) {
      map.get(page.parentId)!.children.push(node)
    } else {
      roots.push(node)
    }
  }

  return roots
}

/**
 * Walk the parent chain of `pageId` upward; returns `true` if
 * `potentialAncestorId` appears somewhere on that chain. Used to
 * prevent a drag from creating a cycle (dropping a parent under its
 * own descendant).
 *
 * This is a linear walk over the flat list — O(depth) after an O(n)
 * map build. A recursive CTE on the backend is the authoritative
 * cycle check (see `block_service::move_page`); this frontend version
 * only guards the UI so we don't even try to request an illegal move.
 */
export function isDescendantOf(
  pageId: string,
  potentialAncestorId: string,
  pages: Block[],
): boolean {
  const byId = new Map(pages.map((p) => [p.id, p]))
  let current = byId.get(pageId)
  while (current?.parentId) {
    if (current.parentId === potentialAncestorId) return true
    current = byId.get(current.parentId)
  }
  return false
}

/**
 * platform/adapt-mobile-layout — the part of a partially loaded tree
 * that can be drawn in place: blocks whose parent chain reaches the top
 * level inside `pages`. While the tree is still arriving, a block whose
 * parent is simply not loaded yet would otherwise be promoted to the
 * top level by `buildTree`, then jump under its parent a moment later.
 */
export function rootedSubset(pages: Block[]): Block[] {
  const byId = new Map(pages.map((p) => [p.id, p]))
  const rooted = new Map<string, boolean>()
  const isRooted = (start: Block): boolean => {
    const chain: Block[] = []
    let current: Block | undefined = start
    let answer = false
    // Bounded by the list size: a parent cycle cannot loop forever.
    for (let steps = 0; current && steps <= pages.length; steps++) {
      const known = rooted.get(current.id)
      if (known !== undefined) {
        answer = known
        break
      }
      chain.push(current)
      if (!current.parentId) {
        answer = true
        break
      }
      current = byId.get(current.parentId)
    }
    for (const b of chain) rooted.set(b.id, answer)
    return answer
  }
  return pages.filter(isRooted)
}
