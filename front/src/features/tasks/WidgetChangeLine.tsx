import { useTranslation } from 'react-i18next'
import type { ValidationChange } from '@/lib/assistant'
import { LIVE_PANELS, type LivePanel } from '@/lib/live'
import type { WidgetType } from '@/lib/types'

/** A widget as `update_dashboard` shows it to the person
 *  (`describe_widgets` in `widget_service.rs`). */
interface ShownWidget {
  type: WidgetType
  x: number
  y: number
  w: number
  h: number
  database?: string | null
  config?: Record<string, unknown>
}

/** dashboards/dashboards-from-agents — one widget an agent wants to add,
 *  remove or change, with all its settings: what is not shown here would
 *  be approved unseen. */
export function WidgetChangeLine({ change }: { change: ValidationChange }) {
  const { t } = useTranslation(['tasks', 'dashboard'])
  const text = (w: ShownWidget) => {
    const { panel, aggregate, ...rest } = w.config ?? {}
    const details = [
      LIVE_PANELS.includes(panel as LivePanel) && t(`dashboard:live.panel.${panel as LivePanel}.label`),
      w.database,
      typeof aggregate === 'string' && t(`dashboard:aggregate.${aggregate as 'count'}`),
      // The column, the note's text or the question.
      ...Object.values(rest),
    ].filter((d) => typeof d === 'string' && d !== '')
    return t('dashboard:frame.position', {
      label: [t(`dashboard:widgetType.${w.type}.label`), ...details].join(' · '),
      column: w.x + 1,
      row: w.y + 1,
      width: w.w * 3,
      count: w.h,
    })
  }
  const before = change.before as ShownWidget | null
  const after = change.after as ShownWidget | null
  return (
    <span className="whitespace-pre-wrap">
      {before && after
        ? t('validation.change', { column: t('validation.widget'), before: text(before), after: text(after) })
        : after
          ? t('validation.newWidget', { widget: text(after) })
          : before && t('validation.removedWidget', { widget: text(before) })}
    </span>
  )
}
