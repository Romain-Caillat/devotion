import { useCallback, useEffect, useState, useSyncExternalStore } from 'react'
import { useTranslation } from 'react-i18next'
import { toast } from 'sonner'
import { Button } from '@/components/ui/button'
import type { Block } from '@/lib/types'
import { blockTitle } from '@/lib/utils'
import { formatBytes, formatRelativeTime } from '@/lib/format'
import { isInstalledApp } from '@/lib/crypto/session'
import { tauriInvoke } from '@/lib/tauri'
import { tauriVaultUsage } from '@/lib/offline/tauriVault'
import {
  OFFLINE_POLICIES,
  purgeLocalReadCache,
  rememberCollections,
  type OfflinePolicy,
} from '@/lib/offline/policy'
import { lastSyncedAt, subscribeSyncStatus } from '@/lib/offline/syncStatus'
import { useIsOffline } from './useOffline'
import { offlinePolicyTexts, useChangeOfflinePolicy, useOfflinePolicy } from './useOfflinePolicy'

/** What this origin (or the installed app's vault files) holds on the
 *  device; null when it cannot say. */
async function estimateUsage(): Promise<number | null> {
  // The installed app keeps its vaults in SQLite, outside the webview.
  const invoke = tauriInvoke()
  if (invoke) return tauriVaultUsage(invoke)
  try {
    const estimate = await navigator.storage?.estimate?.()
    return typeof estimate?.usage === 'number' ? estimate.usage : null
  } catch {
    return null
  }
}

/**
 * platform/work-offline, step 5 — Settings › Offline: every database
 * with what it lets this device keep (changeable here as on the
 * database), the space used, and a way to clear what is kept for
 * reading.
 */
export function OfflinePanel({ pages }: { pages: Block[] }) {
  const { t } = useTranslation(['settings', 'database', 'common'])
  const databases = pages.filter((p) => p.type === 'collection')
  const [usage, setUsage] = useState<number | null | undefined>(undefined)
  const [purging, setPurging] = useState(false)

  const refreshUsage = useCallback(() => {
    void estimateUsage().then(setUsage)
  }, [])
  useEffect(refreshUsage, [refreshUsage])
  useEffect(() => rememberCollections(pages), [pages])

  const purge = async () => {
    setPurging(true)
    try {
      await purgeLocalReadCache()
      toast.success(t('settings:offline.purged'))
    } catch {
      toast.error(t('settings:offline.purgeFailed'))
    } finally {
      setPurging(false)
      refreshUsage()
    }
  }

  return (
    <div className="space-y-4">
      <p className="text-sm text-muted-foreground">{t('settings:offline.intro')}</p>
      {databases.length === 0 ? (
        <p className="text-sm text-muted-foreground">{t('settings:offline.empty')}</p>
      ) : (
        <ul aria-label={t('settings:offline.listAriaLabel')} className="divide-y divide-border">
          {databases.map((db) => (
            <DatabasePolicyRow key={db.id} database={db} />
          ))}
        </ul>
      )}
      <p className="text-xs text-muted-foreground">
        {t(isInstalledApp() ? 'database:offlinePolicy.appNote' : 'database:offlinePolicy.webNote')}
      </p>
      <p className="text-sm text-foreground" data-testid="offline-usage">
        {usage === undefined
          ? null
          : usage === null
            ? t('settings:offline.usageUnknown')
            : t('settings:offline.usage', { used: formatBytes(usage) })}
      </p>
      <div className="space-y-1">
        <Button variant="outline" onClick={() => void purge()} disabled={purging}>
          {t('settings:offline.purge')}
        </Button>
        <p className="text-xs text-muted-foreground">{t('settings:offline.purgeHint')}</p>
      </div>
    </div>
  )
}

function DatabasePolicyRow({ database }: { database: Block }) {
  const { t } = useTranslation(['settings', 'database', 'common'])
  const policy = useOfflinePolicy(database.id)
  const change = useChangeOfflinePolicy()
  const offline = useIsOffline()
  const texts = offlinePolicyTexts()
  const name = blockTitle(database, t('common:untitledDatabase'))
  const syncedAt = useSyncExternalStore(subscribeSyncStatus, () => lastSyncedAt(database.id))

  return (
    <li className="flex flex-wrap items-center justify-between gap-2 py-2">
      <div className="min-w-0">
        <p className="truncate text-sm text-foreground">{name}</p>
        <p className="text-xs text-muted-foreground">{texts[policy].hint}</p>
        {policy !== 'never' && (
          <p className="text-xs text-muted-foreground" data-testid="offline-synced">
            {syncedAt === null
              ? t('settings:offline.notSynced')
              : t('settings:offline.syncedAt', { when: formatRelativeTime(syncedAt) })}
          </p>
        )}
      </div>
      <select
        aria-label={t('settings:offline.selectAriaLabel', { name })}
        value={policy}
        disabled={offline}
        title={offline ? t('database:offlinePolicy.needsNetwork') : undefined}
        onChange={(e) => void change(database.id, e.target.value as OfflinePolicy)}
        className="h-8 rounded-md border border-border bg-background px-2 text-sm pointer-coarse:h-11"
      >
        {OFFLINE_POLICIES.map((p) => (
          <option key={p} value={p}>
            {texts[p].label}
          </option>
        ))}
      </select>
    </li>
  )
}
