import { useTranslation } from 'react-i18next'
import { useIsPending, useServingFromVault } from './useOffline'

/**
 * platform/work-offline, step 4 — a small dot next to a page or an
 * entry whose change made on this device waits for the server. Shown
 * without the server only: online, a save leaves within a second and a
 * blinking dot would be noise.
 */
export function PendingMark({ id }: { id: string }) {
  const { t } = useTranslation('sidebar')
  const offline = useServingFromVault()
  const pending = useIsPending(id)
  if (!offline || !pending) return null
  const label = t('offline.pending.mark')
  return (
    <span
      role="img"
      aria-label={label}
      title={label}
      className="ml-1.5 inline-block size-1.5 shrink-0 rounded-full bg-amber-500 align-middle"
    />
  )
}
