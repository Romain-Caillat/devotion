import { useEffect, useRef } from 'react'
import { useSubscription } from 'urql'
import { BLOCK_CHANGED_SUBSCRIPTION } from './queries'

export interface BlockChangeEvent {
  id: string
  eventType: 'INSERT' | 'UPDATE' | 'DELETE'
  blockType: string
  /** Story 2.9 — the changed block's `parent_id`. `null` for top-level
   *  pages (parent_id NULL on the row). */
  parentId: string | null
  /** Story 2.9 — the enclosing collection's id. `null` outside a
   *  collection context (regular page tree, top-level page).
   *  Subscribers should `if (event.collectionId !== ourCollectionId) return`
   *  to skip refetches that don't concern them. */
  collectionId: string | null
}

interface SubscriptionData {
  blockChanged: BlockChangeEvent
}

/**
 * Subscribes to block change events from the GraphQL subscription.
 * Calls onChange whenever any block is created, updated, or deleted.
 *
 * Used by App.tsx to refresh page tree and current page on real-time changes.
 */
export function useBlockChangeSubscription(onChange: (event: BlockChangeEvent) => void) {
  // Keep latest callback in a ref so the subscription doesn't restart on each render
  const onChangeRef = useRef(onChange)
  useEffect(() => {
    onChangeRef.current = onChange
  }, [onChange])

  const [result] = useSubscription<SubscriptionData>({ query: BLOCK_CHANGED_SUBSCRIPTION })

  useEffect(() => {
    if (result.data?.blockChanged) {
      onChangeRef.current(result.data.blockChanged)
    }
  }, [result.data])
}
