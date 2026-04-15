import { useCallback, useEffect, useState } from 'react'
import { useNavigate, useParams } from 'react-router'
import { toast } from 'sonner'
import { getBlockGql } from '@/lib/api'
import type { Block } from '@/lib/types'
import { errorMessage } from '@/lib/utils'
import { Skeleton } from '@/components/ui/skeleton'
import { TableView } from './TableView'

/**
 * Top-level route for `/database/:id`.
 *
 * Fetches the collection block via the existing GraphQL `block(id)` query
 * (works for any block type) and renders the Table view. Loading state
 * uses a skeleton matching the `PageSkeleton` aesthetic.
 *
 * Error handling keeps the user on the page with a Retry affordance and a
 * persistent error toast — we DO NOT auto-navigate home on transient
 * failures (network blips, timeouts, 500s) because that strips the user's
 * context. The only branches that nudge the user away are explicit
 * `NOT_FOUND` results and "wrong block type" mismatches, which are
 * surfaced as a toast and an inline error UI but still let the user
 * navigate manually via the sidebar.
 */
export function DatabaseView() {
  const { id } = useParams<{ id: string }>()
  const navigate = useNavigate()
  const [collection, setCollection] = useState<Block | null>(null)
  const [loading, setLoading] = useState(true)
  const [error, setError] = useState<string | null>(null)
  // Bumped on every Retry click to re-trigger the fetch effect.
  const [retryCounter, setRetryCounter] = useState(0)

  useEffect(() => {
    if (!id) return
    let cancelled = false
    setLoading(true)
    setError(null)
    getBlockGql(id)
      .then((block) => {
        if (cancelled) return
        if (block.type !== 'collection') {
          // Block exists but is not a database — surface the same toast
          // we'd show for an unexpected error so the user is never moved
          // around silently.
          const message = 'This block is not a database'
          setError(message)
          toast.error(message)
          return
        }
        setCollection(block)
      })
      .catch((e) => {
        if (cancelled) return
        const message = errorMessage(e, 'Failed to load database')
        setError(message)
        toast.error(message)
      })
      .finally(() => {
        if (!cancelled) setLoading(false)
      })
    return () => {
      cancelled = true
    }
  }, [id, retryCounter])

  const handleCollectionUpdated = useCallback((updated: Block) => {
    setCollection(updated)
  }, [])

  const handleRetry = useCallback(() => {
    setRetryCounter((n) => n + 1)
  }, [])

  if (loading) {
    return (
      <div
        role="status"
        aria-busy="true"
        aria-label="Loading database"
        className="flex-1 px-4 py-8 md:px-12 md:py-12"
      >
        <div className="mx-auto w-full max-w-[960px]">
          <Skeleton className="mb-6 h-8 w-1/3" />
          <Skeleton className="h-32 w-full" />
        </div>
      </div>
    )
  }

  if (error || !collection) {
    return (
      <div
        role="alert"
        className="flex flex-1 flex-col items-center justify-center gap-3 text-center text-muted-foreground"
      >
        <p>{error ?? 'Database not found'}</p>
        <div className="flex gap-2">
          <button
            type="button"
            onClick={handleRetry}
            className="rounded-md border border-border bg-background px-3 py-1.5 text-sm text-foreground hover:bg-muted"
          >
            Retry
          </button>
          <button
            type="button"
            onClick={() => navigate('/')}
            className="rounded-md px-3 py-1.5 text-sm text-muted-foreground hover:text-foreground"
          >
            Back to home
          </button>
        </div>
      </div>
    )
  }

  return (
    <TableView
      collection={collection}
      onCollectionUpdated={handleCollectionUpdated}
    />
  )
}
