import { useState } from 'react'
import { Eye, EyeOff } from 'lucide-react'
import { useTranslation } from 'react-i18next'
import { Popover, PopoverContent, PopoverTrigger } from '@/components/ui/popover'
import type { SelectOption } from '@/lib/types'

interface KanbanHiddenColumnsProps {
  /** The hidden options of the grouped column, in board order. */
  hidden: SelectOption[]
  /** Show one column again, or every one on `null`. */
  onShow: (optionId: string | null) => void
}

/**
 * polish-columns — the Kanban toolbar entry that lists the columns this
 * view hides and shows them again. Only rendered while at least one is
 * hidden, so it stays reachable even when every column is hidden.
 */
export function KanbanHiddenColumns({ hidden, onShow }: KanbanHiddenColumnsProps) {
  const { t } = useTranslation('databaseLayouts')
  const [open, setOpen] = useState(false)
  if (hidden.length === 0) return null
  return (
    <Popover open={open} onOpenChange={setOpen}>
      <PopoverTrigger className="inline-flex items-center gap-1.5 rounded-md px-2 py-1 text-xs text-muted-foreground pointer-coarse:min-h-11 hover:bg-muted hover:text-foreground focus:outline-none focus:ring-2 focus:ring-ring">
        <EyeOff size={14} aria-hidden />
        <span>{t('kanban.hidden.trigger', { count: hidden.length })}</span>
      </PopoverTrigger>
      <PopoverContent align="start" className="w-64 p-2" aria-label={t('kanban.hidden.label')}>
        <ul className="flex flex-col gap-0.5">
          {hidden.map((option) => (
            <li key={option.id}>
              <button
                type="button"
                onClick={() => {
                  if (hidden.length === 1) setOpen(false)
                  onShow(option.id)
                }}
                aria-label={t('kanban.hidden.show', { column: option.name })}
                className="flex w-full items-center gap-2 rounded px-2 py-1 text-left text-xs pointer-coarse:min-h-11 hover:bg-muted focus:outline-none focus:ring-2 focus:ring-ring"
              >
                <Eye size={14} aria-hidden className="shrink-0 text-muted-foreground" />
                <span className="truncate">{option.name}</span>
              </button>
            </li>
          ))}
        </ul>
        {hidden.length > 1 && (
          <button
            type="button"
            onClick={() => {
              setOpen(false)
              onShow(null)
            }}
            className="mt-1 w-full rounded px-2 py-1 text-left text-xs font-medium text-muted-foreground pointer-coarse:min-h-11 hover:bg-muted hover:text-foreground focus:outline-none focus:ring-2 focus:ring-ring"
          >
            {t('kanban.hidden.showAll')}
          </button>
        )}
      </PopoverContent>
    </Popover>
  )
}
