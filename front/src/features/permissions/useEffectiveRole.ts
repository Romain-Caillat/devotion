import { useEffect, useState } from 'react'
import { getEffectiveRoleOnBlock } from '@/lib/api'
import type { EffectiveRole } from '@/lib/types'

/**
 * Story 4.3 — fetch the caller's effective role on a block. Used by
 * the Share trigger button to decide whether to render itself.
 *
 * Returns `'none'` until the first round-trip resolves; consumers
 * gate on `>= 'admin'` to render the trigger.
 */
export function useEffectiveRole(blockId: string | null): EffectiveRole {
  const [role, setRole] = useState<EffectiveRole>('none')

  useEffect(() => {
    if (!blockId) {
      setRole('none')
      return
    }
    let cancelled = false
    void getEffectiveRoleOnBlock(blockId)
      .then((r) => {
        if (!cancelled) setRole(r)
      })
      .catch(() => {
        if (!cancelled) setRole('none')
      })
    return () => {
      cancelled = true
    }
  }, [blockId])

  return role
}
