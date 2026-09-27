import { useSyncExternalStore } from 'react'
import { useTranslation } from 'react-i18next'
import { Check, CloudOff, Loader2, TriangleAlert } from 'lucide-react'
import { getSaveSnapshot, subscribeSaveState } from '@/lib/saveQueue'

/** Tells the user whether they can close the window. */
export function SaveIndicator() {
  const { state } = useSyncExternalStore(subscribeSaveState, getSaveSnapshot)
  const { t } = useTranslation('editor')
  if (state === 'idle') return null
  const view = {
    saving: { Icon: Loader2, label: t('saveIndicator.saving'), className: 'text-muted-foreground', spin: true },
    saved: { Icon: Check, label: t('saveIndicator.saved'), className: 'text-muted-foreground', spin: false },
    retrying: {
      Icon: CloudOff,
      label: t('saveIndicator.offline'),
      className: 'text-amber-600 dark:text-amber-400',
      spin: false,
    },
    error: { Icon: TriangleAlert, label: t('saveIndicator.error'), className: 'text-destructive', spin: false },
  }[state]
  return (
    <span
      role="status"
      aria-live="polite"
      data-testid="save-indicator"
      data-state={state}
      className={`flex items-center gap-1 px-2 text-xs ${view.className}`}
    >
      <view.Icon size={12} aria-hidden className={view.spin ? 'animate-spin' : undefined} />
      <span className="sr-only sm:not-sr-only">{view.label}</span>
    </span>
  )
}
