import type { Block } from '@/lib/types'

/**
 * platform/work-offline — a page or entry created outside the shell's
 * own gestures (re-created from "À récupérer"): the shell adds it to
 * the page tree at once, as it does for its own creates.
 */
export const PAGE_CREATED_EVENT = 'devotion:page-created'

export function announcePageCreated(page: Block): void {
  if (typeof window === 'undefined') return
  window.dispatchEvent(new CustomEvent<Block>(PAGE_CREATED_EVENT, { detail: page }))
}

export function onPageCreatedElsewhere(listener: (page: Block) => void): () => void {
  const handler = (e: Event) => listener((e as CustomEvent<Block>).detail)
  window.addEventListener(PAGE_CREATED_EVENT, handler)
  return () => window.removeEventListener(PAGE_CREATED_EVENT, handler)
}
