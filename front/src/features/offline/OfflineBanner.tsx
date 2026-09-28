import { CloudOff } from 'lucide-react'
import { useTranslation } from 'react-i18next'
import { useIsOffline, useUnsentChanges } from './useOffline'

/**
 * platform/work-offline — a discreet pill at the bottom centre while
 * the browser is offline or the server does not answer. It floats over
 * the page so it stays in sight on a phone, whose sidebar (with the
 * pending counter) is a closed drawer; it carries the count too.
 */
export function OfflineBanner({ bottom }: { bottom?: string }) {
  const { t } = useTranslation('sidebar')
  const offline = useIsOffline()
  const unsent = useUnsentChanges()
  if (!offline) return null
  const browserOffline = typeof navigator !== 'undefined' && navigator.onLine === false
  return (
    <div
      role="status"
      style={{ bottom: bottom ?? 'calc(0.75rem + env(safe-area-inset-bottom))' }}
      className="pointer-events-none fixed left-1/2 z-40 flex max-w-[calc(100vw-2rem)] -translate-x-1/2 items-center gap-2 rounded-full border border-border bg-background/95 px-3 py-1 text-xs text-muted-foreground shadow-sm backdrop-blur"
    >
      <CloudOff size={13} aria-hidden="true" className="shrink-0" />
      <span className="truncate">
        {browserOffline ? t('offline.banner.offline') : t('offline.banner.unreachable')}
      </span>
      {unsent.length > 0 && (
        <span className="shrink-0 font-medium text-foreground">
          {t('offline.pending.button', { count: unsent.length })}
        </span>
      )}
    </div>
  )
}
