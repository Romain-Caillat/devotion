import { useState, type FormEvent } from 'react'
import { useTranslation } from 'react-i18next'
import { LanguagePicker } from '@/components/LanguagePicker'
import { checkServerOrigin, saveServerOrigin } from '@/lib/serverOrigin'

const inputClass =
  'rounded border border-input bg-background px-3 py-2 disabled:opacity-60 focus:outline-none focus:ring-1 focus:ring-ring'
const primaryClass =
  'rounded bg-primary px-4 py-2 text-sm font-medium text-primary-foreground hover:bg-primary/90 disabled:opacity-60 focus:outline-none focus:ring-1 focus:ring-ring'

/**
 * platform/work-offline — first start of the installed app: where is
 * this household's Devotion server? The address is checked against its
 * health route before it is kept on the device; the app then reloads
 * and talks to that server for everything. Never shown on the web.
 */
export function ServerSetupScreen({
  check = checkServerOrigin,
  onSaved = () => window.location.reload(),
}: {
  check?: typeof checkServerOrigin
  onSaved?: () => void
}) {
  const { t } = useTranslation('auth')
  const [address, setAddress] = useState('')
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string | null>(null)

  const submit = async (e: FormEvent) => {
    e.preventDefault()
    if (busy) return
    setBusy(true)
    setError(null)
    const result = await check(address)
    if (!result.ok) {
      setError(t(`serverSetup.errors.${result.reason}`))
      setBusy(false)
      return
    }
    try {
      saveServerOrigin(result.origin)
    } catch {
      setError(t('serverSetup.errors.notSaved'))
      setBusy(false)
      return
    }
    onSaved()
  }

  return (
    <main className="flex min-h-screen flex-col items-center justify-center gap-4 bg-background p-4">
      <form
        onSubmit={(e) => void submit(e)}
        className="flex w-full max-w-[400px] flex-col gap-4 rounded-md border border-border bg-card p-6 shadow-sm"
        aria-busy={busy}
        noValidate
      >
        <h1 className="text-2xl font-bold">{t('serverSetup.title')}</h1>
        <p className="text-sm text-muted-foreground">{t('serverSetup.intro')}</p>
        <label className="flex flex-col gap-1 text-sm">
          <span>{t('serverSetup.addressLabel')}</span>
          <input
            type="url"
            name="server"
            inputMode="url"
            autoComplete="url"
            autoCapitalize="none"
            spellCheck={false}
            placeholder={t('serverSetup.placeholder')}
            value={address}
            onChange={(e) => setAddress(e.target.value)}
            disabled={busy}
            className={inputClass}
          />
        </label>
        <button type="submit" disabled={busy || !address.trim()} className={primaryClass}>
          {busy ? t('serverSetup.checking') : t('serverSetup.connect')}
        </button>
        <p role="alert" className="min-h-[1.25rem] text-sm text-destructive">
          {error}
        </p>
      </form>
      <LanguagePicker />
    </main>
  )
}
