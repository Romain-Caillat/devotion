import { useCallback, useEffect, useRef, useState } from 'react'
import { useTranslation } from 'react-i18next'
import { useDocumentTitle } from '@/lib/documentTitle'
import {
  ApiError,
  listAuditEvents,
  listUsers,
  type AuditCategory,
  type AuditEntry,
  type AuditFilters,
  type UserSummary,
} from '@/lib/api'
import { errorText } from '@/features/settings/errorText'
import { formatDateTime } from '@/lib/format'
import { CATEGORIES, categoryLabel, describeActor, describeEvent } from './describe'

const PAGE_SIZE = 50

/** `YYYY-MM-DD` from a date input, as the start of that local day. */
function startOfDay(value: string): string | undefined {
  if (!value) return undefined
  const d = new Date(`${value}T00:00:00`)
  return Number.isNaN(d.getTime()) ? undefined : d.toISOString()
}

/** The day after `value`, so "to" includes the whole chosen day. */
function endOfDay(value: string): string | undefined {
  if (!value) return undefined
  const d = new Date(`${value}T00:00:00`)
  if (Number.isNaN(d.getTime())) return undefined
  d.setDate(d.getDate() + 1)
  return d.toISOString()
}

const selectClass =
  'rounded border border-border bg-background px-2 py-1 text-sm pointer-coarse:min-h-11'

/**
 * access/build-audit-log — the security journal, newest first. Read
 * only: nothing here can change or remove an event.
 */
export function AuditLogView() {
  const { t } = useTranslation(['audit', 'common'])
  const [category, setCategory] = useState<AuditCategory | ''>('')
  const [actor, setActor] = useState('')
  const [from, setFrom] = useState('')
  const [to, setTo] = useState('')
  const [users, setUsers] = useState<UserSummary[]>([])
  const [entries, setEntries] = useState<AuditEntry[]>([])
  const [nextCursor, setNextCursor] = useState<string | null>(null)
  const [loading, setLoading] = useState(true)
  const [error, setError] = useState<string | null>(null)
  const [unavailable, setUnavailable] = useState(false)
  // Answers to an older filter set arrive late; only the latest counts.
  const generation = useRef(0)

  const load = useCallback(
    async (cursor: string | null) => {
      const gen = ++generation.current
      setLoading(true)
      setError(null)
      const filters: AuditFilters = {
        category: category || undefined,
        actor: actor || undefined,
        from: startOfDay(from),
        to: endOfDay(to),
        cursor: cursor ?? undefined,
        limit: PAGE_SIZE,
      }
      try {
        const page = await listAuditEvents(filters)
        if (gen !== generation.current) return
        setEntries((prev) => (cursor === null ? page.entries : [...prev, ...page.entries]))
        setNextCursor(page.nextCursor)
      } catch (e) {
        if (gen !== generation.current) return
        if (e instanceof ApiError && e.status === 404) {
          setUnavailable(true)
        } else {
          setError(errorText(e, 'audit', t('view.loadFailed')))
        }
      } finally {
        if (gen === generation.current) setLoading(false)
      }
    },
    [category, actor, from, to, t],
  )

  useEffect(() => {
    void load(null)
  }, [load])

  useEffect(() => {
    listUsers()
      .then(setUsers)
      .catch(() => setUsers([]))
  }, [])

  // Someone who may not read the log sees no heading: the tab names nothing.
  useDocumentTitle(unavailable ? null : t('view.title'))

  if (unavailable) {
    return (
      <div className="flex flex-1 items-center justify-center text-sm text-muted-foreground">
        <p>{t('view.adminsOnly')}</p>
      </div>
    )
  }

  const filtered = Boolean(category || actor || from || to)

  return (
    <div className="flex-1 overflow-y-auto px-4 py-8 max-md:pb-24 md:px-24 md:py-12">
      <h1 className="text-3xl font-bold tracking-tight text-foreground">{t('view.title')}</h1>
      <p className="mt-1 text-sm text-muted-foreground">
        {t('view.intro')}
      </p>

      <div className="mt-6 flex flex-wrap items-end gap-3" role="search">
        <label className="flex flex-col gap-1 text-xs text-muted-foreground">
          {t('filters.kind')}
          <select
            aria-label={t('filters.kindAriaLabel')}
            className={selectClass}
            value={category}
            onChange={(e) => setCategory(e.target.value as AuditCategory | '')}
          >
            <option value="">{t('filters.allEvents')}</option>
            {CATEGORIES.map((c) => (
              <option key={c} value={c}>
                {categoryLabel(c)}
              </option>
            ))}
          </select>
        </label>
        <label className="flex flex-col gap-1 text-xs text-muted-foreground">
          {t('filters.person')}
          <select
            aria-label={t('filters.person')}
            className={selectClass}
            value={actor}
            onChange={(e) => setActor(e.target.value)}
          >
            <option value="">{t('filters.everyone')}</option>
            {users.map((u) => (
              <option key={u.id} value={u.id}>
                {u.email}
              </option>
            ))}
          </select>
        </label>
        <label className="flex flex-col gap-1 text-xs text-muted-foreground">
          {t('filters.from')}
          <input
            type="date"
            aria-label={t('filters.from')}
            className={selectClass}
            value={from}
            onChange={(e) => setFrom(e.target.value)}
          />
        </label>
        <label className="flex flex-col gap-1 text-xs text-muted-foreground">
          {t('filters.to')}
          <input
            type="date"
            aria-label={t('filters.to')}
            className={selectClass}
            value={to}
            onChange={(e) => setTo(e.target.value)}
          />
        </label>
        {filtered && (
          <button
            type="button"
            className="rounded-md px-2 py-1 text-sm text-muted-foreground hover:bg-muted hover:text-foreground pointer-coarse:min-h-11"
            onClick={() => {
              setCategory('')
              setActor('')
              setFrom('')
              setTo('')
            }}
          >
            {t('filters.clear')}
          </button>
        )}
      </div>

      <div className="mt-6">
        {error && <p className="text-sm text-destructive">{error}</p>}
        {!error && !loading && entries.length === 0 && (
          <p className="text-sm text-muted-foreground">
            {filtered ? t('view.noMatch') : t('view.empty')}
          </p>
        )}
        {entries.length > 0 && (
          <ul className="divide-y divide-border rounded-md border border-border">
            {entries.map((entry) => (
              <li
                key={entry.id}
                className="flex flex-col gap-0.5 px-4 py-3 md:flex-row md:items-baseline md:gap-4"
              >
                <time
                  dateTime={entry.occurredAt}
                  className="shrink-0 text-xs text-muted-foreground md:w-44"
                >
                  {formatDateTime(entry.occurredAt)}
                </time>
                <span
                  className={
                    entry.event === 'sign_in_failed' || entry.event === 'sign_in_locked'
                      ? 'min-w-0 break-words text-sm text-destructive'
                      : 'min-w-0 break-words text-sm'
                  }
                >
                  <span className="font-medium">{describeActor(entry)}</span>{' '}
                  {describeEvent(entry)}
                </span>
              </li>
            ))}
          </ul>
        )}
        {loading && <p className="mt-3 text-sm text-muted-foreground">{t('common:status.loading')}</p>}
        {!loading && nextCursor !== null && (
          <button
            type="button"
            className="mt-3 rounded-md border border-border px-3 py-1.5 text-sm hover:bg-muted pointer-coarse:min-h-11"
            onClick={() => void load(nextCursor)}
          >
            {t('view.older')}
          </button>
        )}
      </div>
    </div>
  )
}
