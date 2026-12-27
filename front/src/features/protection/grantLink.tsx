import { toast } from 'sonner'
import { useTranslation } from 'react-i18next'
import { i18n } from '@/i18n'
import { goTo } from '@/lib/appNavigation'
import { isCryptoError } from '@/lib/crypto/errors'
import { isIosApp } from '@/lib/crypto/session'
import { isPasskeyCancel } from '@/lib/webauthn'

/**
 * access/enforce-encryption-tiers — Settings › Data protection, with the
 * "Autoriser une clé d'accès" form already open (`ProtectionPanel` reads
 * the query; the hash scrolls to the section).
 */
export const GRANT_PASSKEY_PATH = '/settings?protection=grant#protection'

/** The query `ProtectionPanel` opens its grant form on. */
export const GRANT_PASSKEY_QUERY = { key: 'protection', value: 'grant' } as const

/**
 * Whether an unlock that failed may mean that no passkey of this device
 * opens the protected fields: no copy answered (`NO_KEY_COPY`), or the
 * passkey prompt ended without an answer. The browser shows a device
 * whose passkey holds no copy nothing it can touch, only a prompt to
 * cancel, and it does not tell a cancel from that case. The iPhone app
 * does tell: only Face ID missing or refusing leads to the form.
 */
export function mayNeedGrant(err: unknown): boolean {
  if (isIosApp()) return isCryptoError(err, 'FACE_ID_NOT_SET_UP') || isCryptoError(err, 'FACE_ID_UNAVAILABLE')
  return isCryptoError(err, 'NO_KEY_COPY') || isPasskeyCancel(err)
}

/** A failed unlock, open or save as a toast; with the way to give this
 *  device's passkey access when that may be the cause. */
export function toastProtectionError(err: unknown, text: string): void {
  if (!mayNeedGrant(err)) {
    toast.error(text)
    return
  }
  toast.error(text, {
    description: isIosApp() ? undefined : i18n.t('protection:grant.fromUnlockHint'),
    action: { label: i18n.t(isIosApp() ? 'protection:faceId.button' : 'protection:grant.fromUnlock'), onClick: () => goTo(GRANT_PASSKEY_PATH) },
  })
}

/** The same way, inline under a dialog's error (nothing when the error
 *  says something else). */
export function GrantPasskeyLink({ error }: { error: unknown }) {
  const { t } = useTranslation('protection')
  if (!mayNeedGrant(error)) return null
  return (
    <p className="text-xs text-muted-foreground">
      {!isIosApp() && <>{t('grant.fromUnlockHint')} </>}
      <a
        href={GRANT_PASSKEY_PATH}
        onClick={(e) => {
          e.preventDefault()
          goTo(GRANT_PASSKEY_PATH)
        }}
        className="font-medium text-primary underline-offset-2 hover:underline"
      >
        {t(isIosApp() ? 'faceId.button' : 'grant.fromUnlock')}
      </a>
    </p>
  )
}
