import type { Block } from '@/lib/types'

/**
 * Build a minimal `Block` for unit tests. Provide only the fields that
 * matter for the test; everything else gets a harmless default. Pass
 * overrides via the second argument to diverge for a specific case
 * (e.g. `makeBlock('id-1', { type: 'collection', properties: {...} })`).
 *
 * Centralizing this factory replaces the per-file `makePage` that was
 * duplicated across PageTree.test, Breadcrumbs.test, App.test,
 * PropertyEditor.test, TableView.test, and PageView.test. Test data
 * should never be the thing that drifts.
 */
export function makeBlock(id: string, overrides: Partial<Block> = {}): Block {
  return {
    id,
    type: 'page',
    parentId: null,
    sortOrder: 1,
    version: 1,
    properties: {},
    encryptionTier: 4,
    alive: true,
    createdBy: null,
    updatedBy: null,
    createdAt: '2026-01-01T00:00:00Z',
    updatedAt: '2026-01-01T00:00:00Z',
    ...overrides,
  }
}

/**
 * Shorthand for the single most common test shape: a page block with a
 * known title and (optionally) a parent id + sort order. Matches the
 * signature the old per-file `makePage` helpers used so call sites
 * port over with a single import change.
 */
export function makePage(
  id: string,
  title: string,
  parentId: string | null = null,
  sortOrder = 1,
): Block {
  return makeBlock(id, {
    parentId,
    sortOrder,
    properties: { title },
  })
}

/**
 * Stub `window.matchMedia` so `useIsMobile()` reports a phone-sized
 * viewport (`true`) or a desktop one (`false`). jsdom ships without
 * `matchMedia`, which the hook treats as desktop; call this in a test
 * that needs the mobile shell and call the returned function afterwards
 * to restore the original.
 */
export function stubViewport(mobile: boolean): () => void {
  const original = window.matchMedia
  window.matchMedia = ((query: string) => ({
    matches: mobile && query.includes('max-width'),
    media: query,
    onchange: null,
    addEventListener: () => {},
    removeEventListener: () => {},
    addListener: () => {},
    removeListener: () => {},
    dispatchEvent: () => false,
  })) as unknown as typeof window.matchMedia
  return () => {
    window.matchMedia = original
  }
}
