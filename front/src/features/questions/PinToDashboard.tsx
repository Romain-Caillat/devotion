import { Pin } from 'lucide-react'
import { useTranslation } from 'react-i18next'
import { toast } from 'sonner'
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuGroup,
  DropdownMenuItem,
  DropdownMenuLabel,
  DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu'
import { addWidget } from '@/lib/api'
import { apiErrorMessage } from '@/lib/errorMessages'
import type { Block } from '@/lib/types'
import { blockTitle } from '@/lib/utils'

/**
 * "Épingler au tableau de bord": the question (never its answer)
 * becomes a widget of the chosen dashboard, asked again by whoever opens
 * it, with their own rights.
 */
export function PinToDashboard({ question, dashboards }: { question: string; dashboards: Block[] }) {
  const { t } = useTranslation('questions')
  const pin = (dashboard: Block) => {
    const name = blockTitle(dashboard, t('pin.untitled'))
    addWidget(dashboard.id, { type: 'question', dataSourceId: null, config: { question } })
      .then(() => toast.success(t('pin.done', { name })))
      .catch((err) => toast.error(apiErrorMessage(err, 'questions') ?? t('pin.failed')))
  }
  return (
    <DropdownMenu>
      <DropdownMenuTrigger className="inline-flex items-center gap-1 rounded px-1.5 py-0.5 text-xs text-muted-foreground hover:bg-muted hover:text-foreground focus:outline-none focus-visible:ring-1 focus-visible:ring-ring pointer-coarse:min-h-11">
        <Pin size={12} aria-hidden />
        {t('pin.button')}
      </DropdownMenuTrigger>
      <DropdownMenuContent sheet align="start" className="min-w-[200px]">
        <DropdownMenuGroup>
          <DropdownMenuLabel>{dashboards.length > 0 ? t('pin.choose') : t('pin.none')}</DropdownMenuLabel>
          {dashboards.map((d) => (
            <DropdownMenuItem key={d.id} onClick={() => pin(d)}>
              {blockTitle(d, t('pin.untitled'))}
            </DropdownMenuItem>
          ))}
        </DropdownMenuGroup>
      </DropdownMenuContent>
    </DropdownMenu>
  )
}
