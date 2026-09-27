import { useEffect, useState } from 'react'
import { Copy } from 'lucide-react'
import { useTranslation } from 'react-i18next'
import { toast } from 'sonner'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import {
  createAppPassword,
  listAppPasswords,
  revokeAppPassword,
  type AppPassword,
  type CreatedAppPassword,
} from '@/lib/api'
import { useAuth } from '@/lib/auth'
import { errorMessage } from '@/lib/utils'

/** The CalDAV address calendar apps connect to (same origin as the app). */
export function calendarServerUrl(): string {
  return `${window.location.origin}/dav/`
}

function copy(text: string, what: string) {
  void navigator.clipboard
    ?.writeText(text)
    .then(() => toast.success(`${what} copied.`))
    .catch(() => toast.error(`Could not copy the ${what.toLowerCase()}.`))
}

function formatDate(iso: string): string {
  return new Date(iso).toLocaleDateString(undefined, {
    day: 'numeric',
    month: 'short',
    year: 'numeric',
  })
}

function CopyField({ label, value }: { label: string; value: string }) {
  return (
    <div className="flex items-center gap-2">
      <span className="w-20 shrink-0 text-xs text-muted-foreground">{label}</span>
      <code className="min-w-0 flex-1 truncate rounded bg-muted px-2 py-1 text-xs">{value}</code>
      <Button
        type="button"
        variant="ghost"
        size="icon-sm"
        aria-label={`Copy ${label.toLowerCase()}`}
        onClick={() => copy(value, label)}
      >
        <Copy size={14} aria-hidden />
      </Button>
    </div>
  )
}

/**
 * calendar-server/serve-caldav — Settings section to connect a phone or
 * desktop calendar app. Databases with a date column show up there as
 * read-only calendars; each app signs in with its own password, shown
 * once (leaving the page forgets it) and revocable here.
 */
export function CalendarAppsPanel() {
  const { t } = useTranslation('calendarApps')
  const { user } = useAuth()
  const [passwords, setPasswords] = useState<AppPassword[] | null>(null)
  const [name, setName] = useState('')
  const [busy, setBusy] = useState(false)
  const [created, setCreated] = useState<CreatedAppPassword | null>(null)

  useEffect(() => {
    let cancelled = false
    listAppPasswords()
      .then((list) => {
        if (!cancelled) setPasswords(list)
      })
      .catch((error) => {
        if (!cancelled) toast.error(errorMessage(error, 'Could not load app passwords'))
      })
    return () => {
      cancelled = true
    }
  }, [])

  async function handleCreate(event: React.FormEvent) {
    event.preventDefault()
    const trimmed = name.trim()
    if (!trimmed) return
    setBusy(true)
    try {
      const minted = await createAppPassword(trimmed)
      setCreated(minted)
      setPasswords((prev) => [minted, ...(prev ?? [])])
      setName('')
    } catch (error) {
      toast.error(errorMessage(error, 'Could not create the app password'))
    } finally {
      setBusy(false)
    }
  }

  async function handleRevoke(id: string) {
    try {
      await revokeAppPassword(id)
      setPasswords((prev) => (prev ?? []).filter((p) => p.id !== id))
      if (created?.id === id) setCreated(null)
    } catch (error) {
      toast.error(errorMessage(error, 'Could not revoke the app password'))
    }
  }

  return (
    <div className="flex flex-col gap-4">
      <p className="text-sm text-muted-foreground">
        Every database with a date column appears as a read-only calendar in your phone or
        computer's calendar app. Add a CalDAV account there with these details.
      </p>

      <div className="flex flex-col gap-2">
        <CopyField label="Server" value={calendarServerUrl()} />
        {user && <CopyField label="Username" value={user.email} />}
        <p className="text-xs text-muted-foreground">
          Password: create one below for each app. It works only for calendars, never to sign
          in to Devotion.
        </p>
        <p className="text-xs text-muted-foreground">{t('panel.contactsHint')}</p>
      </div>

      {created && (
        <div
          role="status"
          className="flex flex-col gap-2 rounded-md border border-amber-500/40 bg-amber-500/10 p-3"
        >
          <p className="text-xs">
            Password for <strong>{created.name}</strong>. Copy it now: it will not be shown
            again.
          </p>
          <CopyField label="Password" value={created.password} />
        </div>
      )}

      <form onSubmit={(e) => void handleCreate(e)} className="flex gap-2">
        <Input
          value={name}
          onChange={(e) => setName(e.target.value)}
          placeholder="App name, e.g. iPhone"
          aria-label="App name"
          maxLength={100}
        />
        <Button type="submit" disabled={busy || !name.trim()}>
          {busy ? 'Creating…' : 'Create password'}
        </Button>
      </form>

      <div className="flex flex-col gap-1">
        {passwords === null ? (
          <p className="text-xs text-muted-foreground">Loading…</p>
        ) : passwords.length === 0 ? (
          <p className="text-xs text-muted-foreground">No app connected yet.</p>
        ) : (
          <ul className="flex flex-col gap-1">
            {passwords.map((p) => (
              <li key={p.id} className="flex items-center gap-2 text-xs">
                <span className="min-w-0 flex-1 truncate font-medium">{p.name}</span>
                <span className="text-muted-foreground">
                  {p.lastUsedAt ? `used ${formatDate(p.lastUsedAt)}` : `created ${formatDate(p.createdAt)}`}
                </span>
                <Button
                  type="button"
                  variant="ghost"
                  size="sm"
                  aria-label={`Revoke ${p.name}`}
                  onClick={() => void handleRevoke(p.id)}
                >
                  Revoke
                </Button>
              </li>
            ))}
          </ul>
        )}
      </div>
    </div>
  )
}
