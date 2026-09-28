import { useEffect, useState } from 'react'
import { Copy } from 'lucide-react'
import { Trans, useTranslation } from 'react-i18next'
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
import { errorText } from '@/features/settings/errorText'
import { formatDate } from '@/lib/format'
import { publicOrigin } from '@/lib/serverOrigin'

/** The CalDAV address calendar apps connect to (same origin as the app). */
export function calendarServerUrl(): string {
  return `${publicOrigin()}/dav/`
}

/** The texts of one copyable field, each a whole sentence. */
interface CopyTexts {
  label: string
  button: string
  copied: string
  failed: string
}

function copy(text: string, texts: CopyTexts) {
  void navigator.clipboard
    ?.writeText(text)
    .then(() => toast.success(texts.copied))
    .catch(() => toast.error(texts.failed))
}

function CopyField({ texts, value }: { texts: CopyTexts; value: string }) {
  const { label } = texts
  return (
    <div className="flex items-center gap-2">
      <span className="w-28 shrink-0 text-xs text-muted-foreground">{label}</span>
      <code className="min-w-0 flex-1 truncate rounded bg-muted px-2 py-1 text-xs">{value}</code>
      <Button
        type="button"
        variant="ghost"
        size="icon-sm"
        aria-label={texts.button}
        onClick={() => copy(value, texts)}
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
  const { t } = useTranslation(['calendarApps', 'common'])
  const { user } = useAuth()
  const [passwords, setPasswords] = useState<AppPassword[] | null>(null)
  const [name, setName] = useState('')
  const [busy, setBusy] = useState(false)
  const [created, setCreated] = useState<CreatedAppPassword | null>(null)
  const field = (which: 'server' | 'username' | 'password'): CopyTexts => {
    switch (which) {
      case 'server':
        return {
          label: t('fields.server.label'),
          button: t('fields.server.copy'),
          copied: t('fields.server.copied'),
          failed: t('fields.server.copyFailed'),
        }
      case 'username':
        return {
          label: t('fields.username.label'),
          button: t('fields.username.copy'),
          copied: t('fields.username.copied'),
          failed: t('fields.username.copyFailed'),
        }
      case 'password':
        return {
          label: t('fields.password.label'),
          button: t('fields.password.copy'),
          copied: t('fields.password.copied'),
          failed: t('fields.password.copyFailed'),
        }
    }
  }

  useEffect(() => {
    let cancelled = false
    listAppPasswords()
      .then((list) => {
        if (!cancelled) setPasswords(list)
      })
      .catch((error) => {
        if (!cancelled) toast.error(errorText(error, 'calendarApps', t('panel.loadFailed')))
      })
    return () => {
      cancelled = true
    }
  }, [t])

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
      toast.error(errorText(error, 'calendarApps', t('panel.createFailed')))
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
      toast.error(errorText(error, 'calendarApps', t('panel.revokeFailed')))
    }
  }

  return (
    <div className="flex flex-col gap-4">
      <p className="text-sm text-muted-foreground">
        {t('panel.intro')}
      </p>

      <div className="flex flex-col gap-2">
        <CopyField texts={field('server')} value={calendarServerUrl()} />
        {user && <CopyField texts={field('username')} value={user.email} />}
        <p className="text-xs text-muted-foreground">
          {t('panel.passwordHint')}
        </p>
        <p className="text-xs text-muted-foreground">{t('panel.contactsHint')}</p>
      </div>

      {created && (
        <div
          role="status"
          className="flex flex-col gap-2 rounded-md border border-amber-500/40 bg-amber-500/10 p-3"
        >
          <p className="text-xs">
            <Trans
              t={t}
              i18nKey="created.intro"
              values={{ name: created.name }}
              components={{ strong: <strong /> }}
            />
          </p>
          <CopyField texts={field('password')} value={created.password} />
        </div>
      )}

      <form onSubmit={(e) => void handleCreate(e)} className="flex gap-2">
        <Input
          value={name}
          onChange={(e) => setName(e.target.value)}
          placeholder={t('form.namePlaceholder')}
          aria-label={t('form.nameLabel')}
          maxLength={100}
        />
        <Button type="submit" disabled={busy || !name.trim()}>
          {busy ? t('form.creating') : t('form.create')}
        </Button>
      </form>

      <div className="flex flex-col gap-1">
        {passwords === null ? (
          <p className="text-xs text-muted-foreground">{t('common:status.loading')}</p>
        ) : passwords.length === 0 ? (
          <p className="text-xs text-muted-foreground">{t('list.empty')}</p>
        ) : (
          <ul className="flex flex-col gap-1">
            {passwords.map((p) => (
              <li key={p.id} className="flex items-center gap-2 text-xs">
                <span className="min-w-0 flex-1 truncate font-medium">{p.name}</span>
                <span className="text-muted-foreground">
                  {p.lastUsedAt
                    ? t('list.used', { date: formatDate(p.lastUsedAt) })
                    : t('list.created', { date: formatDate(p.createdAt) })}
                </span>
                <Button
                  type="button"
                  variant="ghost"
                  size="sm"
                  aria-label={t('list.revokeLabel', { name: p.name })}
                  onClick={() => void handleRevoke(p.id)}
                >
                  {t('common:actions.revoke')}
                </Button>
              </li>
            ))}
          </ul>
        )}
      </div>
    </div>
  )
}
