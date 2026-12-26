import { useEffect, useRef, useState } from 'react'
import { format, isValid, parseISO } from 'date-fns'
import { Calendar as CalendarIcon } from 'lucide-react'
import { useTranslation } from 'react-i18next'
import { Calendar } from '@/components/ui/calendar'
import { Popover, PopoverContent, PopoverTrigger } from '@/components/ui/popover'
import { dateFnsLocale } from '@/lib/format'
import { timedInstant, toWireDate } from '../calendarDate'

interface DateCellProps {
  value: unknown
  /** Emits a UTC ISO 8601 string (`2026-05-01T00:00:00Z`, or the picked
   * day at the value's own time) or `null`. */
  onCommit: (next: string | null) => void
  ariaLabel: string
  alwaysEditing?: boolean
}

/**
 * Date cell — shadcn Calendar popover. Stores values as canonical UTC
 * ISO 8601 (`...Z`); the backend normalizes anyway, but emitting the
 * canonical shape keeps the wire payload minimal and the round-trip
 * obvious.
 *
 * Displays the date with date-fns in the language on screen
 * (`dateFnsLocale`), compact form: "1 mai 2026" / "1 May 2026".
 */
export function DateCell({ value, onCommit, ariaLabel, alwaysEditing }: DateCellProps) {
  useTranslation() // re-render on a language switch (month names)
  const currentDate = parseStoredDate(value)
  const [open, setOpen] = useState(alwaysEditing ?? false)
  const triggerRef = useRef<HTMLButtonElement>(null)

  useEffect(() => {
    if (alwaysEditing) {
      // Auto-focus the trigger so keyboard users can Enter/Space to open
      // the popover without a preceding click.
      requestAnimationFrame(() => triggerRef.current?.focus())
    }
  }, [alwaysEditing])

  const handleSelect = (selected: Date | undefined) => {
    if (!selected) {
      onCommit(null)
    } else {
      const [y, m, d] = [selected.getFullYear(), selected.getMonth(), selected.getDate()]
      // A value with a time keeps it: only the day was picked. Otherwise
      // commit UTC midnight on the selected date, so the backend
      // canonicalization is a no-op and the wire value matches the
      // stored value verbatim.
      const time = timedInstant(value)
      onCommit(
        toWireDate(
          time
            ? new Date(y, m, d, time.getHours(), time.getMinutes(), time.getSeconds())
            : new Date(Date.UTC(y, m, d)),
        ),
      )
    }
    if (!alwaysEditing) setOpen(false)
  }

  const displayLabel = currentDate
    ? format(currentDate, 'd MMM yyyy', { locale: dateFnsLocale() })
    : null

  return (
    <Popover open={open} onOpenChange={setOpen}>
      <PopoverTrigger
        ref={triggerRef}
        type="button"
        className="flex w-full items-center gap-2 px-2 py-1 text-left text-sm hover:bg-muted focus:outline-none focus:ring-2 focus:ring-ring"
        aria-label={ariaLabel}
      >
        <CalendarIcon className="h-3.5 w-3.5 text-muted-foreground" aria-hidden="true" />
        {displayLabel ?? <span className="text-muted-foreground">—</span>}
      </PopoverTrigger>
      <PopoverContent sheet className="w-auto p-0" align="start">
        <Calendar
          mode="single"
          selected={currentDate ?? undefined}
          onSelect={handleSelect}
          captionLayout="dropdown"
        />
      </PopoverContent>
    </Popover>
  )
}

function parseStoredDate(raw: unknown): Date | null {
  if (typeof raw !== 'string' || raw.length === 0) return null
  const iso = parseISO(raw)
  return isValid(iso) ? iso : null
}
