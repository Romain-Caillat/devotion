import { useCallback, useSyncExternalStore } from 'react'
import { useTranslation } from 'react-i18next'
import { History } from 'lucide-react'
import {
  servedFromVaultAt,
  servingFromVault,
  subscribeServed,
  subscribeServingFromVault,
} from '@/lib/offline/readCache'
import { formatDateTime } from '@/lib/format'
import { cn } from '@/lib/utils'

/** When the copy of `blockId` on screen was saved on this device, or
 *  null when it came from the server. */
export function useServedFromVaultAt(blockId: string | null | undefined): number | null {
  const get = useCallback(() => (blockId ? servedFromVaultAt(blockId) : null), [blockId])
  return useSyncExternalStore(subscribeServed, get)
}

/** True while screens read from this device (no server). */
export function useReadingFromVault(): boolean {
  return useSyncExternalStore(subscribeServingFromVault, servingFromVault)
}

/**
 * platform/work-offline — "Version du …" next to a page or database
 * shown from this device's copy; nothing when it came from the server.
 */
export function VaultVersionMarker({ blockId, className }: { blockId: string | null | undefined; className?: string }) {
  const { t } = useTranslation('sidebar')
  const at = useServedFromVaultAt(blockId)
  if (at === null) return null
  return (
    <span
      className={cn('inline-flex items-center gap-1 text-xs text-muted-foreground', className)}
      title={t('offline.versionHint')}
      data-testid="vault-version"
    >
      <History className="size-3" aria-hidden />
      {t('offline.version', { date: formatDateTime(at) })}
    </span>
  )
}
