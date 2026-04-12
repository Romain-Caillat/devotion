import { useEffect, useRef } from 'react'
import { useSubscription } from 'urql'
import { BLOCK_CHANGED_SUBSCRIPTION } from './queries'

export interface BlockChangeEvent {
  id: string
  eventType: 'INSERT' | 'UPDATE' | 'DELETE'
  blockType: string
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
