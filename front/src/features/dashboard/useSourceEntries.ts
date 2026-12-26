import { useCallback, useEffect, useRef, useState } from 'react'
import { ApiError, listFilteredCollectionEntries } from '@/lib/api'
import { apiErrorMessage } from '@/lib/errorMessages'
import { emptyViewConfig, type Block } from '@/lib/types'
import { useBlockChangeSubscription } from '@/lib/useBlockChangeSubscription'

/** A wall has nobody to press "Retry". */
const RETRY_MS = 30_000

/** A network cut has no code of its own; offline, `vaultExchange` gives one. */
const NO_ANSWER = ['UNKNOWN_ERROR', 'OFFLINE_UNAVAILABLE']

/**
 * Every entry of a widget's database, read again on each change to one of
 * them. `sourceId` is null when there is nothing to read.
 *
 * A refresh the server did not answer keeps the entries on screen, with
 * `error` set; a refusal drops them. `error` is the translated wording,
 * '' when none is known.
 */
export function useSourceEntries(sourceId: string | null) {
  const [entries, setEntries] = useState<Block[] | null>(null)
  const [error, setError] = useState<string | null>(null)
  // The newest read wins; leaving bumps it too.
  const seqRef = useRef(0)

  const refetch = useCallback(async () => {
    if (!sourceId) return
    const seq = ++seqRef.current
    try {
      const list = await listFilteredCollectionEntries(sourceId, emptyViewConfig())
      if (seq !== seqRef.current) return
      setEntries(list)
      setError(null)
    } catch (err) {
      if (seq !== seqRef.current) return
      // A code is the server's own answer: access may be gone.
      if (err instanceof ApiError && !NO_ANSWER.includes(err.code)) setEntries(null)
      setError(apiErrorMessage(err, 'dashboard') ?? '')
    }
  }, [sourceId])

  useEffect(() => {
    setEntries(null)
    setError(null)
    void refetch()
    const seq = seqRef
    return () => {
      seq.current++
    }
  }, [refetch])

  const failed = error !== null
  useEffect(() => {
    if (!failed) return
    const timer = window.setInterval(() => void refetch(), RETRY_MS)
    return () => window.clearInterval(timer)
  }, [failed, refetch])

  useBlockChangeSubscription(
    useCallback(
      (event) => {
        if (!sourceId || event.collectionId !== sourceId || event.blockType !== 'page') return
        void refetch()
      },
      [sourceId, refetch],
    ),
  )

  /** Show an entry's new values before the server has them. A read already
   *  under way is dropped: it holds the old ones. */
  const replace = useCallback((next: Block) => {
    seqRef.current++
    setEntries((prev) => prev?.map((e) => (e.id === next.id ? next : e)) ?? null)
  }, [])

  return { entries, error, refetch, replace }
}
