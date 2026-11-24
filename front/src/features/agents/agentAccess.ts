import { useEffect, useSyncExternalStore } from 'react'
import { getAgentAccess, type AgentAccess, type AgentChannel } from '@/lib/api'

/**
 * intelligence/share-with-agents — the person's agents and what is
 * shared with them, fetched once and shared by every reader (the share
 * dialog, the sidebar mark). `refreshAgentAccess` after a share or a
 * revoke brings everyone up to date.
 */
let current: AgentAccess | null = null
let inflight: Promise<AgentAccess | null> | null = null
const listeners = new Set<() => void>()

function subscribe(listener: () => void): () => void {
  listeners.add(listener)
  return () => listeners.delete(listener)
}

export function refreshAgentAccess(): Promise<AgentAccess | null> {
  inflight ??= Promise.resolve()
    .then(() => getAgentAccess())
    .then((access) => {
      current = access
      listeners.forEach((l) => l())
      return access
    })
    // Offline or signed out: nothing to show, nothing to break.
    .catch(() => current)
    .finally(() => {
      inflight = null
    })
  return inflight
}

export function useAgentAccess(): AgentAccess | null {
  const access = useSyncExternalStore(subscribe, () => current, () => null)
  useEffect(() => {
    if (current === null) void refreshAgentAccess()
  }, [])
  return access
}

/** The channels `blockId` is shared with directly, in a stable order. */
export function sharedChannels(access: AgentAccess | null, blockId: string): AgentChannel[] {
  if (!access) return []
  const found = new Set(access.shared.filter((s) => s.blockId === blockId).map((s) => s.channel))
  return (['local', 'mobile'] as const).filter((c) => found.has(c))
}

/** For tests: forget what was fetched. */
export function resetAgentAccess(): void {
  current = null
  inflight = null
}
