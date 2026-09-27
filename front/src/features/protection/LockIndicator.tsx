import { LockOpen } from 'lucide-react'
import { useTranslation } from 'react-i18next'
import { toast } from 'sonner'
import { useUnlockSession } from '@/lib/crypto/useUnlockSession'

/**
 * access/enforce-encryption-tiers — while protected fields are open on
 * this device, a pill at the top centre of the window (clear of the
 * page header's icon and share controls) says so (Secret: the
 * minutes left) with "Verrouiller maintenant". Nothing shows while
 * everything is locked. It floats over the page rather than sitting in
 * the sidebar, so it stays in sight on a phone, whose sidebar is a
 * closed drawer.
 */
export function LockIndicator() {
  const { t } = useTranslation('protection')
  const { secret, yubikey, session } = useUnlockSession({ tickMs: 15_000 })
  if (!secret && !yubikey) return null
  const minutes = Math.max(1, Math.ceil(session.remainingMs('secret') / 60_000))
  return (
    <div
      role="status"
      aria-label={t('lock.ariaLabel')}
      className="fixed top-[max(0.5rem,env(safe-area-inset-top))] left-1/2 z-40 -translate-x-1/2 flex items-center gap-2 rounded-full border border-amber-500/40 bg-background/95 py-1 pr-1 pl-3 text-xs shadow-sm backdrop-blur"
    >
      <LockOpen size={13} aria-hidden="true" className="text-amber-600 dark:text-amber-400" />
      {secret && <span>{t('lock.secret', { count: minutes })}</span>}
      {yubikey && <span>{t('lock.yubikey')}</span>}
      <button
        type="button"
        onClick={() => {
          session.lockAll()
          toast.success(t('lock.locked'))
        }}
        className="rounded-full bg-muted px-2 py-0.5 font-medium hover:bg-muted/70 pointer-coarse:min-h-11"
      >
        {t('lock.lockNow')}
      </button>
    </div>
  )
}
