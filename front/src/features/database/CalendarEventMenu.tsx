import { useState } from 'react'
import { useTranslation } from 'react-i18next'
import { toast } from 'sonner'
import {
  DropdownMenuGroup,
  DropdownMenuLabel,
  DropdownMenuRadioGroup,
  DropdownMenuRadioItem,
  DropdownMenuSeparator,
} from '@/components/ui/dropdown-menu'
import { updateBlock } from '@/lib/api'
import type { Block, Property } from '@/lib/types'

/** What a database's events carry in phone calendars. */
export interface CalendarEvent {
  location?: string
  description?: string
  alarmMinutes?: number
}

export const ALARM_CHOICES = [0, 15, 30, 60, 1440] as const

export function calendarEventOf(collection: Pick<Block, 'properties'>): CalendarEvent {
  const raw = collection.properties.calendarEvent
  return raw && typeof raw === 'object' ? (raw as CalendarEvent) : {}
}

const NONE = '__none__'

/**
 * calendar-server/enrich-calendar-events — in the database's menu: which
 * columns become the place and the notes of its events in phone
 * calendars, and how long before the start the phone alerts. Nothing
 * chosen, only the title leaves, as before. Shown only for a database
 * with a date column (the only kind served as a calendar).
 */
export function CalendarEventMenu({
  collection,
  onCollectionUpdated,
  disabled,
}: {
  collection: Block
  onCollectionUpdated: (updated: Block) => void
  disabled: boolean
}) {
  const { t } = useTranslation('database')
  const [saving, setSaving] = useState(false)
  const schema = Array.isArray(collection.properties.schema)
    ? (collection.properties.schema as Property[])
    : []
  if (!schema.some((p) => p.type === 'date')) return null
  const columns = schema.filter((p) => ['text', 'select', 'multi-select', 'url'].includes(p.type))
  const current = calendarEventOf(collection)

  function save(next: CalendarEvent) {
    setSaving(true)
    const clean: CalendarEvent = {}
    if (next.location) clean.location = next.location
    if (next.description) clean.description = next.description
    if (next.alarmMinutes !== undefined) clean.alarmMinutes = next.alarmMinutes
    updateBlock(collection.id, { calendarEvent: clean })
      .then(onCollectionUpdated, () => toast.error(t('calendarEvent.saveFailed')))
      .finally(() => setSaving(false))
  }

  const subLabel = (text: string) => (
    <p className="px-1.5 pt-1 text-xs text-muted-foreground">{text}</p>
  )

  const columnGroup = (key: 'location' | 'description') => (
    <>
      {subLabel(t(`calendarEvent.${key}`))}
      <DropdownMenuRadioGroup
        value={current[key] ?? NONE}
        onValueChange={(v) => save({ ...current, [key]: v === NONE ? undefined : v })}
      >
        <DropdownMenuRadioItem value={NONE} disabled={disabled || saving}>
          {t('calendarEvent.none')}
        </DropdownMenuRadioItem>
        {columns.map((c) => (
          <DropdownMenuRadioItem key={c.name} value={c.name} disabled={disabled || saving}>
            {c.name}
          </DropdownMenuRadioItem>
        ))}
      </DropdownMenuRadioGroup>
    </>
  )

  return (
    <>
      <DropdownMenuSeparator />
      <DropdownMenuGroup>
        <DropdownMenuLabel>{t('calendarEvent.title')}</DropdownMenuLabel>
        {columns.length > 0 && columnGroup('location')}
        {columns.length > 0 && columnGroup('description')}
        {subLabel(t('calendarEvent.alarm'))}
        <DropdownMenuRadioGroup
          value={current.alarmMinutes === undefined ? NONE : String(current.alarmMinutes)}
          onValueChange={(v) =>
            save({ ...current, alarmMinutes: v === NONE ? undefined : Number(v) })
          }
        >
          <DropdownMenuRadioItem value={NONE} disabled={disabled || saving}>
            {t('calendarEvent.noAlarm')}
          </DropdownMenuRadioItem>
          {ALARM_CHOICES.map((m) => (
            <DropdownMenuRadioItem key={m} value={String(m)} disabled={disabled || saving}>
              {t(`calendarEvent.alarmChoice.${m}`)}
            </DropdownMenuRadioItem>
          ))}
        </DropdownMenuRadioGroup>
      </DropdownMenuGroup>
    </>
  )
}
