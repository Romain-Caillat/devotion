import { useTranslation } from 'react-i18next'

/**
 * Story 4.4 — shown when a guest navigates to a block OUTSIDE the
 * share-token scope (the backend gate 404s it). Same invisible-denial
 * posture as a logged-out stranger — no hint the block exists.
 */
export function GuestNotFound() {
  const { t } = useTranslation('guest')
  return (
    <div
      className="flex min-h-screen flex-col items-center justify-center gap-3 px-6 text-center"
      data-testid="guest-not-found"
    >
      <h1 className="text-2xl font-semibold text-foreground">{t('notFound.title')}</h1>
      <p className="max-w-md text-sm text-muted-foreground">{t('notFound.body')}</p>
    </div>
  )
}
