import { useEffect, useId, useRef, useState, type FormEvent } from 'react'
import { useTranslation } from 'react-i18next'
import { toast } from 'sonner'
import { Lock, ShieldCheck } from 'lucide-react'
import {
  AlertDialog,
  AlertDialogAction,
  AlertDialogCancel,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogTitle,
} from '@/components/ui/alert-dialog'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { ItemMenuItem } from '@/components/ui/item-menu'
import { SettingsItemRow } from '@/features/settings/SettingsItemRow'
import { errorText } from '@/features/settings/errorText'
import {
  createMailbox,
  deleteMailbox,
  guessMailbox,
  isAlreadyAdded,
  listMailboxes,
  mailErrorCode,
  syncMailbox,
  testMailbox,
  type Mailbox,
  type MailboxInput,
  type MailProvider,
} from '@/lib/mail'
import { formatSyncedAt, mailErrorText } from './mailText'

/** While a copy runs, the list is read again this often. */
const POLL_MS = 5000

const DEFAULT_PORT = 993

/**
 * capture/sync-mailboxes — Settings › Mail: the person's own mailboxes,
 * copied read-only. Add one (server guessed from the address, editable),
 * test it, copy now, remove it. The app password is typed into an
 * uncontrolled field: it never sits in React state or in the page's
 * markup, is sent in a request body only, is cleared once the add is
 * sent, and is never shown again.
 */
export function MailboxesPanel() {
  const { t } = useTranslation(['mail', 'common'])
  const [mailboxes, setMailboxes] = useState<Mailbox[] | null>(null)
  const [adding, setAdding] = useState(false)
  const [syncing, setSyncing] = useState<string | null>(null)
  const [pendingRemove, setPendingRemove] = useState<Mailbox | null>(null)
  const [removing, setRemoving] = useState(false)

  useEffect(() => {
    let cancelled = false
    listMailboxes()
      .then((list) => !cancelled && setMailboxes(list))
      .catch((err) => {
        if (!cancelled) toast.error(errorText(err, 'mail', t('panel.loadFailed')))
      })
    return () => {
      cancelled = true
    }
  }, [t])

  // A copy in progress (or the first one, waiting): read the list again
  // until it settles, so the count and the time follow without a reload.
  const copying = mailboxes?.some((m) => m.status === 'syncing' || m.status === 'pending') ?? false
  useEffect(() => {
    if (!copying) return
    let cancelled = false
    const timer = setTimeout(() => {
      listMailboxes()
        .then((list) => !cancelled && setMailboxes(list))
        .catch(() => {
          // The next action or visit reads it again.
        })
    }, POLL_MS)
    return () => {
      cancelled = true
      clearTimeout(timer)
    }
  }, [copying, mailboxes])

  const replace = (updated: Mailbox) =>
    setMailboxes((prev) => (prev ?? []).map((m) => (m.id === updated.id ? updated : m)))

  const handleSync = async (m: Mailbox) => {
    setSyncing(m.id)
    try {
      replace(await syncMailbox(m.id))
    } catch (err) {
      toast.error(errorText(err, 'mail', t('list.syncFailed')))
    } finally {
      setSyncing(null)
    }
  }

  const confirmRemove = async () => {
    if (!pendingRemove) return
    setRemoving(true)
    try {
      await deleteMailbox(pendingRemove.id)
      const id = pendingRemove.id
      setMailboxes((prev) => (prev ?? []).filter((m) => m.id !== id))
      setPendingRemove(null)
      toast.success(t('remove.done'))
    } catch (err) {
      toast.error(errorText(err, 'mail', t('remove.failed')))
    } finally {
      setRemoving(false)
    }
  }

  return (
    <div className="flex flex-col gap-4">
      <div className="flex flex-col gap-1.5 text-sm text-muted-foreground">
        <p>{t('panel.intro')}</p>
        <p className="flex items-start gap-1.5">
          <ShieldCheck size={14} className="mt-0.5 shrink-0" aria-hidden />
          {t('panel.readOnly')}
        </p>
        <p className="flex items-start gap-1.5">
          <Lock size={14} className="mt-0.5 shrink-0" aria-hidden />
          {t('panel.private')}
        </p>
      </div>

      {mailboxes === null ? (
        <p className="text-xs text-muted-foreground">{t('common:status.loading')}</p>
      ) : mailboxes.length === 0 ? (
        <p className="text-sm">{t('panel.empty')}</p>
      ) : (
        <ul className="flex flex-col gap-2" aria-label={t('panel.listLabel')}>
          {mailboxes.map((m) => (
            <SettingsItemRow
              key={m.id}
              name={m.address}
              detail={<MailboxStatusLine mailbox={m} />}
              busy={syncing === m.id}
              primary={
                <>
                  <Button
                    type="button"
                    variant="outline"
                    size="sm"
                    aria-label={t('list.syncLabel', { address: m.address })}
                    disabled={syncing === m.id || m.status === 'syncing'}
                    onClick={() => void handleSync(m)}
                  >
                    {t('list.sync')}
                  </Button>
                  <Button
                    type="button"
                    variant="ghost"
                    size="sm"
                    aria-label={t('list.removeLabel', { address: m.address })}
                    onClick={() => setPendingRemove(m)}
                  >
                    {t('list.remove')}
                  </Button>
                </>
              }
              menuItems={
                <>
                  <ItemMenuItem disabled={syncing === m.id} onClick={() => void handleSync(m)}>
                    {t('list.sync')}
                  </ItemMenuItem>
                  <ItemMenuItem variant="destructive" onClick={() => setPendingRemove(m)}>
                    {t('list.remove')}
                  </ItemMenuItem>
                </>
              }
            />
          ))}
        </ul>
      )}

      {adding ? (
        <AddMailboxForm
          onCancel={() => setAdding(false)}
          onAdded={(created) => {
            setMailboxes((prev) => [...(prev ?? []), created])
            setAdding(false)
          }}
        />
      ) : (
        <div>
          <Button type="button" size="sm" onClick={() => setAdding(true)}>
            {t('add.open')}
          </Button>
        </div>
      )}

      <AlertDialog
        open={pendingRemove !== null}
        onOpenChange={(open) => !open && !removing && setPendingRemove(null)}
      >
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>
              {pendingRemove && t('remove.title', { address: pendingRemove.address })}
            </AlertDialogTitle>
            <AlertDialogDescription>{t('remove.description')}</AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel disabled={removing}>{t('remove.cancel')}</AlertDialogCancel>
            <AlertDialogAction onClick={() => void confirmRemove()} disabled={removing}>
              {t('remove.confirm')}
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </div>
  )
}

/** Server · count · last copy, then the last failure if any. */
function MailboxStatusLine({ mailbox: m }: { mailbox: Mailbox }) {
  const { t } = useTranslation('mail')
  const count = t('list.count', { count: m.message_count })
  const parts = [m.host]
  if (m.last_synced_at) parts.push(t('list.syncedAt', { count, when: formatSyncedAt(m.last_synced_at) }))
  else if (m.status === 'pending') parts.push(t('list.pending'))
  else parts.push(count)
  if (m.status === 'syncing') parts.push(t('list.syncing'))
  return (
    <>
      {parts.join(' · ')}
      {m.last_error && m.status !== 'syncing' && (
        <span role="alert" className="block text-destructive">
          {t('list.lastError', { error: mailErrorText(m.last_error) })}
        </span>
      )}
    </>
  )
}

type Outcome = { kind: 'ok' } | { kind: 'error'; text: string }

/** Gmail and iCloud need two-step sign-in, then an app password. */
function ProviderHelp({ provider }: { provider: MailProvider | null }) {
  const { t } = useTranslation('mail')
  const text =
    provider === 'gmail' ? t('help.gmail') : provider === 'icloud' ? t('help.icloud') : t('help.other')
  return <p className="text-xs text-muted-foreground">{text}</p>
}

function AddMailboxForm({
  onCancel,
  onAdded,
}: {
  onCancel: () => void
  onAdded: (created: Mailbox) => void
}) {
  const { t } = useTranslation('mail')
  const ids = { address: useId(), host: useId(), port: useId(), username: useId(), password: useId() }
  const [step, setStep] = useState<'address' | 'server'>('address')
  const [address, setAddress] = useState('')
  const [provider, setProvider] = useState<MailProvider | null>(null)
  const [guessed, setGuessed] = useState<'found' | 'unknown' | 'failed'>('unknown')
  const [host, setHost] = useState('')
  const [port, setPort] = useState(String(DEFAULT_PORT))
  const [username, setUsername] = useState('')
  // Uncontrolled on purpose: the password is read from the field when
  // sent, and never copied into state (nor into the `value` attribute
  // React would write for a controlled field).
  const passwordRef = useRef<HTMLInputElement>(null)
  const [hasPassword, setHasPassword] = useState(false)
  const [busy, setBusy] = useState<'guess' | 'test' | 'add' | null>(null)
  const [outcome, setOutcome] = useState<Outcome | null>(null)

  const clearPassword = () => {
    if (passwordRef.current) passwordRef.current.value = ''
    setHasPassword(false)
  }

  const refusal = (err: unknown, withCode: 'add.testFailed' | 'add.addFailed', fallback: string): string => {
    if (isAlreadyAdded(err)) return t('add.alreadyAdded')
    const code = mailErrorCode(err)
    return code ? t(withCode, { error: mailErrorText(code) }) : errorText(err, 'mail', fallback)
  }

  const handleGuess = async (e: FormEvent) => {
    e.preventDefault()
    const trimmed = address.trim()
    if (!trimmed || busy) return
    setBusy('guess')
    setOutcome(null)
    try {
      const guess = await guessMailbox(trimmed)
      setProvider(guess.provider)
      setHost(guess.host ?? '')
      setPort(String(guess.port || DEFAULT_PORT))
      setGuessed(guess.provider ? 'found' : 'unknown')
    } catch (err) {
      if (mailErrorCode(err) === 'invalid_address') {
        setOutcome({ kind: 'error', text: mailErrorText('invalid_address') })
        setBusy(null)
        return
      }
      setProvider(null)
      setHost('')
      setPort(String(DEFAULT_PORT))
      setGuessed('failed')
    }
    setAddress(trimmed)
    setUsername(trimmed)
    setStep('server')
    setBusy(null)
  }

  /** The body to send, or null (with the reason shown) when the port is wrong. */
  const input = (): MailboxInput | null => {
    const portNumber = Number(port)
    if (!Number.isInteger(portNumber) || portNumber < 1 || portNumber > 65535) {
      setOutcome({ kind: 'error', text: t('add.invalidPort') })
      return null
    }
    const login = username.trim()
    return {
      address,
      ...(login ? { username: login } : {}),
      password: passwordRef.current?.value ?? '',
      host: host.trim(),
      port: portNumber,
    }
  }

  const handleTest = async () => {
    if (busy) return
    const body = input()
    if (!body) return
    setBusy('test')
    setOutcome(null)
    try {
      const result = await testMailbox(body)
      setOutcome(
        result.ok
          ? { kind: 'ok' }
          : { kind: 'error', text: t('add.testFailed', { error: mailErrorText(result.error) }) },
      )
    } catch (err) {
      setOutcome({ kind: 'error', text: refusal(err, 'add.testFailed', t('add.testFailedUnknown')) })
    } finally {
      setBusy(null)
    }
  }

  const handleAdd = async (e: FormEvent) => {
    e.preventDefault()
    if (busy) return
    const body = input()
    if (!body) return
    setBusy('add')
    setOutcome(null)
    try {
      const created = await createMailbox(body)
      clearPassword()
      toast.success(t('add.added'))
      onAdded(created)
    } catch (err) {
      // Sent once, gone: a refused password is typed again.
      clearPassword()
      setOutcome({ kind: 'error', text: refusal(err, 'add.addFailed', t('add.addFailedUnknown')) })
    } finally {
      setBusy(null)
    }
  }

  const changed = () => {
    if (outcome) setOutcome(null)
  }

  const outcomeLine = outcome && (
    <p
      role={outcome.kind === 'ok' ? 'status' : 'alert'}
      className={outcome.kind === 'ok' ? 'text-sm text-emerald-700 dark:text-emerald-400' : 'text-sm text-destructive'}
    >
      {outcome.kind === 'ok' ? t('add.testOk') : outcome.text}
    </p>
  )

  if (step === 'address') {
    return (
      <form
        className="flex flex-col gap-3 rounded-md border border-border p-3 text-sm"
        aria-label={t('add.title')}
        onSubmit={(e) => void handleGuess(e)}
        noValidate
      >
        <p className="font-medium">{t('add.title')}</p>
        <div className="flex flex-col gap-1">
          <label htmlFor={ids.address} className="font-medium">
            {t('add.address')}
          </label>
          <Input
            id={ids.address}
            type="email"
            inputMode="email"
            autoComplete="email"
            spellCheck={false}
            placeholder={t('add.addressPlaceholder')}
            value={address}
            onChange={(e) => {
              setAddress(e.target.value)
              changed()
            }}
            maxLength={320}
          />
        </div>
        {outcomeLine}
        <div className="flex justify-end gap-2">
          <Button type="button" variant="ghost" size="sm" onClick={onCancel}>
            {t('add.cancel')}
          </Button>
          <Button type="submit" size="sm" disabled={!address.trim() || busy !== null}>
            {busy === 'guess' ? t('add.guessing') : t('add.next')}
          </Button>
        </div>
      </form>
    )
  }

  const ready = Boolean(host.trim() && port.trim() && hasPassword) && busy === null

  return (
    <form
      className="flex flex-col gap-3 rounded-md border border-border p-3 text-sm"
      aria-label={t('add.title')}
      onSubmit={(e) => void handleAdd(e)}
      noValidate
    >
      <p className="font-medium">{t('add.title')}</p>
      <div className="flex flex-wrap items-center gap-2">
        <span className="min-w-0 truncate font-medium">{address}</span>
        <Button
          type="button"
          variant="link"
          size="sm"
          onClick={() => {
            clearPassword()
            setOutcome(null)
            setStep('address')
          }}
        >
          {t('add.changeAddress')}
        </Button>
      </div>
      <p className="text-xs text-muted-foreground">
        {guessed === 'found' && provider
          ? t('add.guessed', { provider: t(`providers.${provider}`) })
          : guessed === 'failed'
            ? t('add.guessFailed')
            : t('add.notGuessed')}
      </p>
      <div className="grid gap-2 sm:grid-cols-[1fr_7rem]">
        <div className="flex flex-col gap-1">
          <label htmlFor={ids.host} className="font-medium">
            {t('add.host')}
          </label>
          <Input
            id={ids.host}
            value={host}
            inputMode="url"
            autoComplete="off"
            spellCheck={false}
            placeholder={t('add.hostPlaceholder')}
            onChange={(e) => {
              setHost(e.target.value)
              changed()
            }}
            maxLength={253}
          />
        </div>
        <div className="flex flex-col gap-1">
          <label htmlFor={ids.port} className="font-medium">
            {t('add.port')}
          </label>
          <Input
            id={ids.port}
            value={port}
            inputMode="numeric"
            autoComplete="off"
            onChange={(e) => {
              setPort(e.target.value.replace(/\D/g, ''))
              changed()
            }}
            maxLength={5}
          />
        </div>
      </div>
      <div className="flex flex-col gap-1">
        <label htmlFor={ids.username} className="font-medium">
          {t('add.username')}
        </label>
        <Input
          id={ids.username}
          value={username}
          autoComplete="username"
          spellCheck={false}
          onChange={(e) => {
            setUsername(e.target.value)
            changed()
          }}
          maxLength={320}
        />
        <p className="text-xs text-muted-foreground">{t('add.usernameHint')}</p>
      </div>
      <div className="flex flex-col gap-1">
        <label htmlFor={ids.password} className="font-medium">
          {t('add.password')}
        </label>
        <Input
          id={ids.password}
          ref={passwordRef}
          type="password"
          autoComplete="new-password"
          spellCheck={false}
          defaultValue=""
          onChange={(e) => {
            setHasPassword(e.target.value !== '')
            changed()
          }}
        />
        <p className="text-xs text-muted-foreground">{t('add.passwordHint')}</p>
        <ProviderHelp provider={provider} />
      </div>
      {outcomeLine}
      <div className="flex flex-wrap justify-end gap-2">
        <Button type="button" variant="ghost" size="sm" onClick={onCancel} disabled={busy === 'add'}>
          {t('add.cancel')}
        </Button>
        <Button type="button" variant="outline" size="sm" disabled={!ready} onClick={() => void handleTest()}>
          {busy === 'test' ? t('add.testing') : t('add.test')}
        </Button>
        <Button type="submit" size="sm" disabled={!ready}>
          {busy === 'add' ? t('add.adding') : t('add.submit')}
        </Button>
      </div>
    </form>
  )
}
