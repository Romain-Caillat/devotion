import { useCallback, useEffect, useState } from 'react'
import { useTranslation } from 'react-i18next'
import { toast } from 'sonner'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { Textarea } from '@/components/ui/textarea'
import { listKeyCopies, listPasskeys } from '@/lib/api'
import { addBackupYubiKey, grantPasskey, setUpProtection } from '@/lib/crypto/enrol'
import type { AuthenticatorKind } from '@/lib/crypto/prf'
import { isInstalledApp, isIosApp } from '@/lib/crypto/session'
import { currentCopies, unlockWithPasskey } from '@/lib/crypto/unlock'
import { forgetTouchId, isMacApp, touchIdHolds } from '@/lib/nativeUnlock'
import { errorText } from '@/features/settings/errorText'
import { formatDate } from '@/lib/format'
import { passkeysSupported } from '@/lib/webauthn'
import { RecoveryCardDialog } from './RecoveryCardDialog'
import { GRANT_PASSKEY_QUERY } from './grantLink'
import { protectionError } from './protectionError'
import { type ProtectionStatus, protectionStatus } from './status'

/** `false` when the browser says it cannot do PRF, `null` when it does
 *  not say (only a first gesture tells). */
function usePrfSupport(): boolean | null {
  const [supported, setSupported] = useState<boolean | null>(null)
  useEffect(() => {
    const pkc = (globalThis as { PublicKeyCredential?: { getClientCapabilities?: () => Promise<Record<string, boolean>> } })
      .PublicKeyCredential
    if (!pkc?.getClientCapabilities) return
    let cancelled = false
    pkc
      .getClientCapabilities()
      .then((caps) => {
        if (!cancelled && typeof caps['extension:prf'] === 'boolean') setSupported(caps['extension:prf'])
      })
      .catch(() => {})
    return () => {
      cancelled = true
    }
  }, [])
  return supported
}

type Mode = 'idle' | 'backup' | 'grant'

/** Reached from a failed unlock ("Autoriser une clé d'accès"): the
 *  grant form is open on arrival. */
function grantAsked(): boolean {
  if (typeof window === 'undefined') return false
  return new URLSearchParams(window.location.search).get(GRANT_PASSKEY_QUERY.key) === GRANT_PASSKEY_QUERY.value
}

/**
 * access/enforce-encryption-tiers — Settings, "Data protection": turn
 * protection on, see which passkeys and whether the paper card open the
 * Secret and YubiKey fields, add a backup YubiKey, make the card, and
 * give a new device's passkey access (with another passkey or the card).
 */
export function ProtectionPanel() {
  const { t } = useTranslation(['protection', 'common'])
  const [status, setStatus] = useState<ProtectionStatus | null>(null)
  const [loadError, setLoadError] = useState<string | null>(null)
  const [mode, setMode] = useState<Mode>(grantAsked() ? 'grant' : 'idle')
  const [cardOpen, setCardOpen] = useState(false)
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string | null>(null)
  /** The Secret key this device opens by Touch ID or Face ID, if any. */
  const [touchIdKey, setTouchIdKey] = useState<string | null>(null)
  const installed = isInstalledApp()
  const mac = isMacApp()
  const ios = isIosApp()
  const own = ios ? 'faceId' : 'touchId'
  const canAsk = mac || passkeysSupported()
  const prf = usePrfSupport()

  const refresh = useCallback(() => {
    Promise.all([listPasskeys(), listKeyCopies()])
      .then(async ([passkeys, copies]) => {
        const keyId = currentCopies(copies, 'secret')[0]?.keyId
        setTouchIdKey(keyId && (await touchIdHolds(keyId)) ? keyId : null)
        setStatus(protectionStatus(passkeys, copies))
        setLoadError(null)
      })
      .catch((e) => setLoadError(errorText(e, 'protection', t('status.loadFailed'))))
  }, [t])
  useEffect(refresh, [refresh])

  const run = async (work: () => Promise<unknown>, done: string, failed: string) => {
    setBusy(true)
    setError(null)
    try {
      await work()
      toast.success(done)
      setMode('idle')
      refresh()
    } catch (e) {
      setError(protectionError(e, failed))
    } finally {
      setBusy(false)
    }
  }

  const setUp = (authenticator: AuthenticatorKind) =>
    void run(() => setUpProtection(authenticator), t('setup.done'), t('setup.failed'))

  return (
    <div className="flex flex-col gap-3">
      <p className="text-muted-foreground">{t('intro')}</p>
      {prf === false && !mac && !ios && (
        <p role="note" className="text-destructive">
          {t('prfUnsupported')}
        </p>
      )}
      {loadError ? (
        <div role="alert" className="flex items-center justify-between gap-2 text-destructive">
          <span>{loadError}</span>
          <Button variant="ghost" size="sm" onClick={refresh}>
            {t('common:actions.retry')}
          </Button>
        </div>
      ) : !status ? (
        <p className="text-muted-foreground">{t('common:status.loading')}</p>
      ) : !status.setUp ? (
        <div className="flex flex-col gap-2">
          <p className="font-medium">{t('setup.title')}</p>
          <p className="text-muted-foreground">{t('setup.body')}</p>
          {!installed && <p className="text-xs text-muted-foreground">{t('setup.browserYubikey')}</p>}
          {ios && <p>{t('faceId.elsewhere')}</p>}
          {!ios && <div className="flex flex-wrap gap-2">
            {/* On the Mac, Touch ID is added after: it cannot sign for the server. */}
            {!mac && (
              <Button size="sm" disabled={busy || !canAsk} onClick={() => setUp('platform')}>
                {t('setup.withDevice')}
              </Button>
            )}
            <Button size="sm" variant="outline" disabled={busy || !canAsk} onClick={() => setUp('security-key')}>
              {t('setup.withYubikey')}
            </Button>
          </div>}
          {busy && <p className="text-muted-foreground">{t('setup.waiting')}</p>}
        </div>
      ) : (
        <>
          <StatusList status={status} />
          {touchIdKey && (
            <div className="flex items-center justify-between gap-2 rounded-md border border-border px-3 py-2">
              <span className="flex flex-col">
                <span className="font-medium">{t(`${own}.title`)}</span>
                <span className="text-xs text-muted-foreground">{t('status.opensSecret')}</span>
              </span>
              <Button
                size="sm"
                variant="ghost"
                disabled={busy}
                onClick={() => void run(() => forgetTouchId(touchIdKey), t(`${own}.removed`), t(`${own}.removeFailed`))}
              >
                {t(`${own}.remove`)}
              </Button>
            </div>
          )}
          <Warnings status={status} installed={installed} />
          {mode === 'backup' ? (
            <BackupForm
              installed={installed}
              busy={busy}
              onCancel={() => setMode('idle')}
              onSubmit={(name) =>
                void run(() => addBackupYubiKey(name), t('backup.done', { name }), t('backup.failed'))
              }
            />
          ) : mode === 'grant' ? (
            <GrantForm
              mac={mac}
              ios={ios}
              hasCard={status.cardCreatedAt !== null}
              busy={busy}
              onCancel={() => setMode('idle')}
              onSubmit={(source, target) =>
                void run(
                  () => grantPasskey(source, target),
                  (mac || ios) && target === 'platform' ? t(`${own}.done`) : t('grant.done'),
                  t('grant.failed'),
                )
              }
            />
          ) : (
            <div className="flex flex-wrap gap-2">
              {!mac && !ios && (
                <Button size="sm" variant="outline" onClick={() => setMode('backup')} disabled={busy}>
                  {t('backup.button')}
                </Button>
              )}
              {!ios && (
                <Button size="sm" variant="outline" onClick={() => setCardOpen(true)} disabled={busy}>
                  {status.cardCreatedAt ? t('card.regenerate') : t('card.create')}
                </Button>
              )}
              <Button size="sm" variant="outline" onClick={() => setMode('grant')} disabled={busy}>
                {t(ios ? 'faceId.button' : 'grant.button')}
              </Button>
              <Button
                size="sm"
                variant="ghost"
                disabled={busy}
                onClick={() => void run(() => unlockWithPasskey('secret'), t('check.done'), t('check.failed'))}
              >
                {t('check.button')}
              </Button>
            </div>
          )}
          {mac && mode === 'idle' && <p className="text-xs text-muted-foreground">{t('backup.macApp')}</p>}
          {ios && mode === 'idle' && <p className="text-xs text-muted-foreground">{t('faceId.limits')}</p>}
          <RecoveryCardDialog
            open={cardOpen}
            replacing={status.cardCreatedAt !== null}
            onClose={() => setCardOpen(false)}
            onSaved={refresh}
          />
        </>
      )}
      {error && (
        <p role="alert" className="text-destructive">
          {error}
        </p>
      )}
    </div>
  )
}

function StatusList({ status }: { status: ProtectionStatus }) {
  const { t } = useTranslation('protection')
  return (
    <ul className="flex flex-col gap-2" aria-label={t('status.ariaLabel')}>
      {status.passkeys.map((p) => (
        <li key={p.id} className="flex flex-col rounded-md border border-border px-3 py-2">
          <span className="font-medium">{p.name}</span>
          <span className="text-xs text-muted-foreground">
            {p.yubikey ? t('status.opensBoth') : p.secret ? t('status.opensSecret') : t('status.opensNothing')}
          </span>
        </li>
      ))}
      <li className="flex flex-col rounded-md border border-border px-3 py-2">
        <span className="font-medium">{t('status.card')}</span>
        <span className="text-xs text-muted-foreground">
          {status.cardCreatedAt
            ? t('status.cardCreated', { date: formatDate(status.cardCreatedAt) })
            : t('status.noCard')}
        </span>
      </li>
    </ul>
  )
}

function Warnings({ status, installed }: { status: ProtectionStatus; installed: boolean }) {
  const { t } = useTranslation('protection')
  const lines: string[] = []
  if (!status.cardCreatedAt) lines.push(t('warnings.noCard'))
  if (!status.yubikeyLevel) lines.push(installed ? t('warnings.noYubikeyLevelApp') : t('warnings.noYubikeyLevel'))
  else if (status.yubikeys < 2) lines.push(t('warnings.oneYubikey'))
  if (lines.length === 0) return null
  return (
    <ul role="status" className="flex list-disc flex-col gap-1 pl-5 text-sm">
      {lines.map((l) => (
        <li key={l}>{l}</li>
      ))}
    </ul>
  )
}

function BackupForm({
  installed,
  busy,
  onCancel,
  onSubmit,
}: {
  installed: boolean
  busy: boolean
  onCancel: () => void
  onSubmit: (name: string) => void
}) {
  const { t } = useTranslation(['protection', 'common'])
  const [name, setName] = useState(() => t('backup.namePlaceholder'))
  return (
    <form
      className="flex flex-col gap-3 rounded-md border border-border p-3"
      onSubmit={(e) => {
        e.preventDefault()
        if (name.trim()) onSubmit(name.trim())
      }}
    >
      <p className="font-medium">{t('backup.title')}</p>
      <p>{t('backup.advice')}</p>
      <p className="text-muted-foreground">{t('backup.steps')}</p>
      {!installed && <p className="text-xs text-muted-foreground">{t('backup.browser')}</p>}
      <label className="flex flex-col gap-1">
        <span className="font-medium">{t('backup.nameLabel')}</span>
        <Input value={name} onChange={(e) => setName(e.target.value)} maxLength={80} />
      </label>
      <div className="flex justify-end gap-2">
        <Button type="button" variant="ghost" size="sm" onClick={onCancel} disabled={busy}>
          {t('common:actions.cancel')}
        </Button>
        <Button type="submit" size="sm" disabled={busy || !name.trim()}>
          {busy ? t('backup.waiting') : t('backup.submit')}
        </Button>
      </div>
    </form>
  )
}

function GrantForm({
  mac,
  ios,
  hasCard,
  busy,
  onCancel,
  onSubmit,
}: {
  mac: boolean
  /** Only the card opens the keys there, and only Face ID can receive one. */
  ios: boolean
  hasCard: boolean
  busy: boolean
  onCancel: () => void
  onSubmit: (source: { kind: 'passkey' } | { kind: 'card'; words: string }, target: AuthenticatorKind) => void
}) {
  const { t } = useTranslation(['protection', 'common'])
  const [source, setSource] = useState<'passkey' | 'card'>(ios ? 'card' : 'passkey')
  const [words, setWords] = useState('')
  const [target, setTarget] = useState<AuthenticatorKind>('platform')
  return (
    <form
      className="flex flex-col gap-3 rounded-md border border-border p-3"
      onSubmit={(e) => {
        e.preventDefault()
        onSubmit(source === 'card' ? { kind: 'card', words } : { kind: 'passkey' }, target)
      }}
    >
      <p className="font-medium">{t(ios ? 'faceId.button' : 'grant.title')}</p>
      <p className="text-muted-foreground">{t(ios ? (hasCard ? 'faceId.intro' : 'faceId.noCard') : mac ? 'grant.introMac' : 'grant.intro')}</p>
      {!ios && <fieldset className="flex flex-col gap-1">
        <legend className="font-medium">{t('grant.sourceLabel')}</legend>
        <label className="flex items-center gap-2">
          <input type="radio" name="grant-source" checked={source === 'passkey'} onChange={() => setSource('passkey')} />
          {t('grant.sourcePasskey')}
        </label>
        <label className="flex items-center gap-2">
          <input
            type="radio"
            name="grant-source"
            checked={source === 'card'}
            disabled={!hasCard}
            onChange={() => setSource('card')}
          />
          {t('grant.sourceCard')}
        </label>
      </fieldset>}
      {source === 'card' && hasCard && (
        <label className="flex flex-col gap-1">
          <span className="font-medium">{t('grant.wordsLabel')}</span>
          <Textarea
            value={words}
            onChange={(e) => setWords(e.target.value)}
            autoComplete="off"
            autoCapitalize="none"
            spellCheck={false}
            rows={3}
          />
          <span className="text-xs text-muted-foreground">{t('grant.wordsHint')}</span>
        </label>
      )}
      {!ios && <fieldset className="flex flex-col gap-1">
        <legend className="font-medium">{t('grant.targetLabel')}</legend>
        <label className="flex items-center gap-2">
          <input type="radio" name="grant-target" checked={target === 'platform'} onChange={() => setTarget('platform')} />
          {t(mac ? 'touchId.title' : 'grant.targetDevice')}
        </label>
        <label className="flex items-center gap-2">
          <input
            type="radio"
            name="grant-target"
            checked={target === 'security-key'}
            onChange={() => setTarget('security-key')}
          />
          {t('grant.targetYubikey')}
        </label>
      </fieldset>}
      <div className="flex justify-end gap-2">
        <Button type="button" variant="ghost" size="sm" onClick={onCancel} disabled={busy}>
          {t('common:actions.cancel')}
        </Button>
        <Button type="submit" size="sm" disabled={busy || (source === 'card' && !words.trim())}>
          {busy ? t(ios ? 'faceId.waiting' : 'grant.waiting') : t(ios ? 'faceId.submit' : 'grant.submit')}
        </Button>
      </div>
    </form>
  )
}
