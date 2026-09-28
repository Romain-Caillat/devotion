import { useCallback, useSyncExternalStore } from 'react'
import { toast } from 'sonner'
import { i18n } from '@/i18n'
import type { Block } from '@/lib/types'
import {
  getPolicy,
  saveOfflinePolicy,
  subscribePolicies,
  type OfflinePolicy,
} from '@/lib/offline/policy'

/** platform/work-offline — what `blockId` lets this device keep. */
export function useOfflinePolicy(blockId: string): OfflinePolicy {
  return useSyncExternalStore(subscribePolicies, () => getPolicy(blockId))
}

/** Save a policy; a failure is said in a toast and resolves to null. */
export function useChangeOfflinePolicy(): (blockId: string, next: OfflinePolicy) => Promise<Block | null> {
  return useCallback(async (blockId, next) => {
    if (getPolicy(blockId) === next) return null
    try {
      return await saveOfflinePolicy(blockId, next)
    } catch {
      toast.error(i18n.t('database:offlinePolicy.saveFailed'))
      return null
    }
  }, [])
}

/** Label and one-line explanation of each policy, in the language on screen. */
export function offlinePolicyTexts(): Record<OfflinePolicy, { label: string; hint: string }> {
  return {
    always: {
      label: i18n.t('database:offlinePolicy.always.label'),
      hint: i18n.t('database:offlinePolicy.always.hint'),
    },
    visited: {
      label: i18n.t('database:offlinePolicy.visited.label'),
      hint: i18n.t('database:offlinePolicy.visited.hint'),
    },
    never: {
      label: i18n.t('database:offlinePolicy.never.label'),
      hint: i18n.t('database:offlinePolicy.never.hint'),
    },
  }
}
