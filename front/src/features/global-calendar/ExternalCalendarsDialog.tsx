import { useEffect, useState } from 'react'
import { toast } from 'sonner'
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog'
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
import { ItemMenu, ItemMenuItem, ItemMenuSeparator } from '@/components/ui/item-menu'
import {
  createExternalCalendar,
  deleteExternalCalendar,
  listExternalCalendars,
  refreshExternalCalendar,
  type ExternalCalendar,
} from '@/lib/api'
import { useTranslation } from 'react-i18next'
import { i18n } from '@/i18n'
import { formatDateTime } from '@/lib/format'
import { codeText } from '@/lib/errorMessages'
import { layoutErrorMessage } from '@/features/database/layoutErrors'

interface ExternalCalendarsDialogProps {
  open: boolean
  onOpenChange: (open: boolean) => void
  /** A calendar was added, refreshed or removed. */
  onChanged: () => void
}

function formatWhen(iso: string): string {
  return formatDateTime(iso, {
    day: 'numeric',
    month: 'short',
    hour: '2-digit',
    minute: '2-digit',
  })
}

function status(c: ExternalCalendar): string {
  const count = i18n.t('globalCalendar:external.eventCount', { count: c.eventCount })
  return c.lastSyncedAt
    ? i18n.t('globalCalendar:external.statusUpdated', { count, when: formatWhen(c.lastSyncedAt) })
    : count
}

function failure(error: unknown, fallback: string): string {
  return layoutErrorMessage(error, fallback, 'globalCalendar')
}

/**
 * calendar-server/ingest-external-calendars — add, refresh and remove
 * read-only subscriptions to external calendars (Google, iCloud,
 * Outlook… by their ICS / webcal address). The address is sent once and
 * never shown again: the list only names its host.
 */
export function ExternalCalendarsDialog({ open, onOpenChange, onChanged }: ExternalCalendarsDialogProps) {
  const { t } = useTranslation(['globalCalendar', 'common'])
  const [calendars, setCalendars] = useState<ExternalCalendar[] | null>(null)
  const [name, setName] = useState('')
  const [url, setUrl] = useState('')
  const [adding, setAdding] = useState(false)
  const [refreshing, setRefreshing] = useState<string | null>(null)
  const [pendingRemove, setPendingRemove] = useState<ExternalCalendar | null>(null)

  useEffect(() => {
    if (!open) return
    let cancelled = false
    listExternalCalendars()
      .then((list) => {
        if (!cancelled) setCalendars(list)
      })
      .catch((error) => {
        if (!cancelled) {
          toast.error(failure(error, i18n.t('globalCalendar:external.errors.load')))
        }
      })
    return () => {
      cancelled = true
    }
  }, [open])

  async function handleAdd(event: React.FormEvent) {
    event.preventDefault()
    if (!name.trim() || !url.trim() || adding) return
    setAdding(true)
    try {
      const created = await createExternalCalendar(name.trim(), url.trim())
      setCalendars((prev) => [...(prev ?? []), created])
      setName('')
      setUrl('')
      onChanged()
    } catch (error) {
      toast.error(failure(error, t('external.errors.add')))
    } finally {
      setAdding(false)
    }
  }

  async function handleRefresh(id: string) {
    setRefreshing(id)
    try {
      const updated = await refreshExternalCalendar(id)
      setCalendars((prev) => (prev ?? []).map((c) => (c.id === id ? updated : c)))
      onChanged()
    } catch (error) {
      toast.error(failure(error, t('external.errors.refresh')))
    } finally {
      setRefreshing(null)
    }
  }

  async function handleRemove(id: string) {
    setPendingRemove(null)
    try {
      await deleteExternalCalendar(id)
      setCalendars((prev) => (prev ?? []).filter((c) => c.id !== id))
      onChanged()
    } catch (error) {
      toast.error(failure(error, t('external.errors.remove')))
    }
  }

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent className="sm:max-w-lg">
        <DialogHeader>
          <DialogTitle>{t('external.title')}</DialogTitle>
          <DialogDescription>{t('external.intro')}</DialogDescription>
        </DialogHeader>

        <form onSubmit={(e) => void handleAdd(e)} className="flex flex-col gap-2">
          <Input
            value={name}
            onChange={(e) => setName(e.target.value)}
            placeholder={t('external.namePlaceholder')}
            aria-label={t('external.nameLabel')}
            maxLength={100}
          />
          <Input
            value={url}
            onChange={(e) => setUrl(e.target.value)}
            placeholder={t('external.urlPlaceholder')}
            aria-label={t('external.urlLabel')}
            autoComplete="off"
            spellCheck={false}
          />
          <Button type="submit" disabled={adding || !name.trim() || !url.trim()} className="self-end">
            {adding ? t('external.adding') : t('external.add')}
          </Button>
        </form>

        <div className="flex flex-col gap-1">
          {calendars === null ? (
            <p className="text-xs text-muted-foreground">{t('common:status.loading')}</p>
          ) : calendars.length === 0 ? (
            <p className="text-xs text-muted-foreground">{t('external.none')}</p>
          ) : (
            <ul className="flex flex-col gap-2">
              {/* `platform/unify-item-menus` — Refresh and Remove open
                  from the row (right-click, long press, Shift+F10).
                  Remove stays a visible button; Refresh shows as one
                  only when the last update failed, where it is the
                  useful next step. */}
              {calendars.map((c) => {
                const showRefresh = Boolean(c.lastError) || refreshing === c.id
                return (
                  <ItemMenu
                    key={c.id}
                    render={
                      <li
                        tabIndex={0}
                        className="flex items-start gap-2 rounded-sm text-xs focus:outline-none focus-visible:ring-2 focus-visible:ring-ring"
                      >
                        <div className="min-w-0 flex-1">
                          <p className="truncate font-medium text-foreground">{c.name}</p>
                          <p className="truncate text-muted-foreground">
                            {c.host} · {status(c)}
                          </p>
                          {c.lastError && (
                            <p role="alert" className="text-destructive">
                              {t('external.lastError', {
                                error:
                                  codeText(c.lastErrorCode, c.lastErrorParams, 'globalCalendar') ??
                                  t('external.lastErrorUnknown'),
                              })}
                            </p>
                          )}
                        </div>
                        {showRefresh && (
                          <Button
                            type="button"
                            variant="ghost"
                            size="sm"
                            aria-label={t('external.refreshLabel', { name: c.name })}
                            disabled={refreshing === c.id}
                            onClick={() => void handleRefresh(c.id)}
                          >
                            {refreshing === c.id ? t('external.refreshing') : t('external.refresh')}
                          </Button>
                        )}
                        <Button
                          type="button"
                          variant="ghost"
                          size="sm"
                          aria-label={t('external.removeLabel', { name: c.name })}
                          onClick={() => setPendingRemove(c)}
                        >
                          {t('common:actions.remove')}
                        </Button>
                      </li>
                    }
                  >
                    <ItemMenuItem
                      disabled={refreshing === c.id}
                      onClick={() => void handleRefresh(c.id)}
                    >
                      {t('external.refresh')}
                    </ItemMenuItem>
                    <ItemMenuSeparator />
                    <ItemMenuItem variant="destructive" onClick={() => setPendingRemove(c)}>
                      {t('common:actions.remove')}
                    </ItemMenuItem>
                  </ItemMenu>
                )
              })}
            </ul>
          )}
        </div>

        {/* The address is never shown again: removed by mistake, it has
            to be found again where the calendar lives. */}
        <AlertDialog
          open={pendingRemove !== null}
          onOpenChange={(o) => {
            if (!o) setPendingRemove(null)
          }}
        >
          <AlertDialogContent>
            <AlertDialogHeader>
              <AlertDialogTitle>
                {t('external.confirmTitle', { name: pendingRemove?.name ?? '' })}
              </AlertDialogTitle>
              <AlertDialogDescription>{t('external.confirmBody')}</AlertDialogDescription>
            </AlertDialogHeader>
            <AlertDialogFooter>
              <AlertDialogCancel>{t('common:actions.cancel')}</AlertDialogCancel>
              <AlertDialogAction
                variant="destructive"
                onClick={() => {
                  if (pendingRemove) void handleRemove(pendingRemove.id)
                }}
              >
                {t('common:actions.remove')}
              </AlertDialogAction>
            </AlertDialogFooter>
          </AlertDialogContent>
        </AlertDialog>
      </DialogContent>
    </Dialog>
  )
}
