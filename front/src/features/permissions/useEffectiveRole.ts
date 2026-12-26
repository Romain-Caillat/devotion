import { useEffect, useState } from 'react'
import { getEffectiveRoleOnBlock } from '@/lib/api'
import type { EffectiveRole } from '@/lib/types'

/**
 * Story 4.3 — fetch the caller's effective role on a block. Used by
 * the Share trigger button to decide whether to render itself, and by
 * each screen to turn read-only for a reader (`isConfirmedReader`).
 *
 * Returns `'none'` until the answer for THIS block arrives, and when it
 * cannot be had: the role on the previous block says nothing here.
 */
export function useEffectiveRole(blockId: string | null): EffectiveRole {
  const [answer, setAnswer] = useState<{ blockId: string; role: EffectiveRole } | null>(null)

  useEffect(() => {
    if (!blockId) return
    let cancelled = false
    void getEffectiveRoleOnBlock(blockId)
      .then((r) => {
        if (!cancelled) setAnswer({ blockId, role: r })
      })
      .catch(() => {
        if (!cancelled) setAnswer(null)
      })
    return () => {
      cancelled = true
    }
  }, [blockId])

  return answer && answer.blockId === blockId ? answer.role : 'none'
}
