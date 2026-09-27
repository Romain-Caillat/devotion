import { useEffect, useState } from 'react'
import { useTranslation } from 'react-i18next'
import { Popover, PopoverContent, PopoverTrigger } from '@/components/ui/popover'
import type { Property } from '@/lib/types'

interface DatePropertyPickerProps {
  dateProperties: Property[]
  onPick: (name: string) => void
}

/**
 * Story 2.6 — shown when Calendar is active, `viewConfig.groupBy` is
 * null, AND the schema has more than one Date property. Mirrors
 * KanbanColumnPicker: auto-open Popover that closes after the user
 * picks the date property to render on.
 */
export function DatePropertyPicker({
  dateProperties,
  onPick,
}: DatePropertyPickerProps) {
  const { t } = useTranslation('database')
  const [open, setOpen] = useState(true)

  useEffect(() => {
    setOpen(true)
  }, [dateProperties.length])

  return (
    <Popover open={open} onOpenChange={setOpen}>
      <PopoverTrigger
        className="mb-3 inline-flex items-center gap-2 self-start rounded border border-border bg-muted/30 px-3 py-2 text-sm text-muted-foreground hover:bg-muted focus:outline-none focus:ring-2 focus:ring-ring"
        aria-label={t('datePropertyPicker.trigger')}
      >
        {t('datePropertyPicker.trigger')}
      </PopoverTrigger>
      <PopoverContent
        sheet
        align="start"
        sideOffset={4}
        className="w-64 p-3"
        aria-label={t('datePropertyPicker.popoverAriaLabel')}
      >
        <p className="mb-2 text-xs text-muted-foreground">
          {t('datePropertyPicker.intro')}
        </p>
        <div className="flex flex-col gap-1">
          {dateProperties.map((p) => (
            <button
              key={p.name}
              type="button"
              className="rounded border border-border bg-background px-2 py-1.5 text-left text-xs hover:bg-muted focus:outline-none focus:ring-2 focus:ring-ring"
              onClick={() => {
                onPick(p.name)
                setOpen(false)
              }}
            >
              {p.name}
            </button>
          ))}
        </div>
      </PopoverContent>
    </Popover>
  )
}
