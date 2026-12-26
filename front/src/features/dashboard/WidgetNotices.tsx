import { useTranslation } from 'react-i18next'

const RETRY =
  'min-h-8 shrink-0 rounded-md border border-input px-2 text-xs hover:bg-muted focus:outline-none focus-visible:ring-2 focus-visible:ring-ring pointer-coarse:min-h-11'

/** A widget with nothing to show because its data did not load. */
export function LoadFailed({ message, onRetry }: { message: string; onRetry: () => void }) {
  const { t } = useTranslation('common')
  return (
    <div className="flex h-full flex-col items-start justify-center gap-2 text-sm">
      <p role="alert" className="text-destructive">
        {message}
      </p>
      <button type="button" onClick={onRetry} className={RETRY}>
        {t('actions.retry')}
      </button>
    </div>
  )
}

/** Under data that is still shown but could not be refreshed. */
export function StaleNote({ onRetry }: { onRetry: () => void }) {
  const { t } = useTranslation(['dashboard', 'common'])
  return (
    <div className="flex shrink-0 items-center justify-between gap-2 text-xs text-muted-foreground">
      <p role="status">{t('widget.stale')}</p>
      <button type="button" onClick={onRetry} className={RETRY}>
        {t('common:actions.retry')}
      </button>
    </div>
  )
}

export function DatabaseGone({ hint }: { hint?: string }) {
  const { t } = useTranslation('dashboard')
  return (
    <div className="flex h-full flex-col items-center justify-center gap-2 text-center text-xs text-muted-foreground">
      <p>{t('widget.databaseNotFound')}</p>
      {hint && <p>{hint}</p>}
    </div>
  )
}
