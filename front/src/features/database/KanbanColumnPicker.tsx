import { useEffect, useState } from 'react'
import { useTranslation } from 'react-i18next'
import { Popover, PopoverContent, PopoverTrigger } from '@/components/ui/popover'
import type { Property } from '@/lib/types'

interface KanbanColumnPickerProps {
  selectProperties: Property[]
  onPick: (name: string) => void
}

/**
 * Story 2.5 — AC10: shown when Kanban is active, `viewConfig.groupBy`
 * is null, AND the schema has more than one Select property. Renders
 * as a Popover (per UX spec line 477: "Popover is the default for
 * secondary UI ... never a Dialog"). Auto-opens on mount; auto-closes
 * after a pick. If the user dismisses without choosing, an inline
 * "Choose a column" banner re-opens the popover on click — never
 * traps the user in a modal.
 */
export function KanbanColumnPicker({
  selectProperties,
  onPick,
}: KanbanColumnPickerProps) {
  const { t } = useTranslation(['databaseLayouts', 'common'])
  const [open, setOpen] = useState(true)

  // Auto-open when the underlying Select-list grows from 1 to many
  // mid-session (e.g. user just added a second Select column).
  useEffect(() => {
    setOpen(true)
  }, [selectProperties.length])

  return (
    <Popover open={open} onOpenChange={setOpen}>
      <PopoverTrigger
        className="mb-3 inline-flex items-center gap-2 self-start rounded border border-border bg-muted/30 px-3 py-2 text-sm text-muted-foreground hover:bg-muted focus:outline-none focus:ring-2 focus:ring-ring"
        aria-label={t('kanban.picker.label')}
      >
        {t('kanban.picker.trigger')}
      </PopoverTrigger>
      <PopoverContent
        sheet
        align="start"
        className="w-64 p-3"
        aria-label={t('kanban.picker.label')}
      >
        <p className="mb-2 text-xs text-muted-foreground">
          {t('kanban.picker.intro')}
        </p>
        <div className="flex flex-col gap-1">
          {selectProperties.map((p) => (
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
