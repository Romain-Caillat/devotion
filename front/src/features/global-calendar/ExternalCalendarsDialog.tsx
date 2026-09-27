import { useEffect, useState } from 'react'
import { toast } from 'sonner'
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog'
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
import { errorMessage } from '@/lib/utils'

interface ExternalCalendarsDialogProps {
  open: boolean
  onOpenChange: (open: boolean) => void
  /** A calendar was added, refreshed or removed. */
  onChanged: () => void
}

function formatWhen(iso: string): string {
  return new Date(iso).toLocaleString(undefined, {
    day: 'numeric',
    month: 'short',
    hour: '2-digit',
    minute: '2-digit',
  })
}

function status(c: ExternalCalendar): string {
  const count = `${c.eventCount} ${c.eventCount === 1 ? 'event' : 'events'}`
  return c.lastSyncedAt ? `${count} · updated ${formatWhen(c.lastSyncedAt)}` : count
}

/**
 * calendar-server/ingest-external-calendars — add, refresh and remove
 * read-only subscriptions to external calendars (Google, iCloud,
 * Outlook… by their ICS / webcal address). The address is sent once and
 * never shown again: the list only names its host.
 */
export function ExternalCalendarsDialog({ open, onOpenChange, onChanged }: ExternalCalendarsDialogProps) {
  const [calendars, setCalendars] = useState<ExternalCalendar[] | null>(null)
  const [name, setName] = useState('')
  const [url, setUrl] = useState('')
  const [adding, setAdding] = useState(false)
  const [refreshing, setRefreshing] = useState<string | null>(null)

  useEffect(() => {
    if (!open) return
    let cancelled = false
    listExternalCalendars()
      .then((list) => {
        if (!cancelled) setCalendars(list)
      })
      .catch((error) => {
        if (!cancelled) toast.error(errorMessage(error, 'Could not load external calendars'))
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
      toast.error(errorMessage(error, 'Could not add this calendar'))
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
      toast.error(errorMessage(error, 'Could not refresh this calendar'))
    } finally {
      setRefreshing(null)
    }
  }

  async function handleRemove(id: string) {
    try {
      await deleteExternalCalendar(id)
      setCalendars((prev) => (prev ?? []).filter((c) => c.id !== id))
      onChanged()
    } catch (error) {
      toast.error(errorMessage(error, 'Could not remove this calendar'))
    }
  }

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent className="sm:max-w-lg">
        <DialogHeader>
          <DialogTitle>External calendars</DialogTitle>
          <DialogDescription>
            Show a Google, iCloud or Outlook calendar here, read-only. Paste its ICS or webcal
            address (for Google: the secret address in iCal format). Only you see it, and it is
            refreshed every half hour.
          </DialogDescription>
        </DialogHeader>

        <form onSubmit={(e) => void handleAdd(e)} className="flex flex-col gap-2">
          <Input
            value={name}
            onChange={(e) => setName(e.target.value)}
            placeholder="Name, e.g. Work"
            aria-label="Calendar name"
            maxLength={100}
          />
          <Input
            value={url}
            onChange={(e) => setUrl(e.target.value)}
            placeholder="webcal://… or https://….ics"
            aria-label="Calendar address"
            autoComplete="off"
            spellCheck={false}
          />
          <Button type="submit" disabled={adding || !name.trim() || !url.trim()} className="self-end">
            {adding ? 'Adding…' : 'Add calendar'}
          </Button>
        </form>

        <div className="flex flex-col gap-1">
          {calendars === null ? (
            <p className="text-xs text-muted-foreground">Loading…</p>
          ) : calendars.length === 0 ? (
            <p className="text-xs text-muted-foreground">No external calendar yet.</p>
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
                              Last update failed: {c.lastError}
                            </p>
                          )}
                        </div>
                        {showRefresh && (
                          <Button
                            type="button"
                            variant="ghost"
                            size="sm"
                            aria-label={`Refresh ${c.name}`}
                            disabled={refreshing === c.id}
                            onClick={() => void handleRefresh(c.id)}
                          >
                            {refreshing === c.id ? 'Refreshing…' : 'Refresh'}
                          </Button>
                        )}
                        <Button
                          type="button"
                          variant="ghost"
                          size="sm"
                          aria-label={`Remove ${c.name}`}
                          onClick={() => void handleRemove(c.id)}
                        >
                          Remove
                        </Button>
                      </li>
                    }
                  >
                    <ItemMenuItem
                      disabled={refreshing === c.id}
                      onClick={() => void handleRefresh(c.id)}
                    >
                      Refresh
                    </ItemMenuItem>
                    <ItemMenuSeparator />
                    <ItemMenuItem variant="destructive" onClick={() => void handleRemove(c.id)}>
                      Remove
                    </ItemMenuItem>
                  </ItemMenu>
                )
              })}
            </ul>
          )}
        </div>
      </DialogContent>
    </Dialog>
  )
}
