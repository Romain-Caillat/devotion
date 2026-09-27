import { useCallback, useEffect, useMemo, useState } from 'react'
import { useTranslation } from 'react-i18next'
import { toast } from 'sonner'
import {
  Dialog,
  DialogContent,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog'
import { Button } from '@/components/ui/button'
import { ApiError, getBlockGql, patchWidget } from '@/lib/api'
import {
  parseCalendarConfig,
  parseMetricsConfig,
  parseTextConfig,
  type Block,
  type MetricsAggregate,
  type Property,
  type WidgetLayoutEntry,
} from '@/lib/types'
import { apiErrorMessage } from '@/lib/errorMessages'
import { parseSchema } from '@/features/database/schema'
import { CollectionListPicker } from './CollectionListPicker'

interface WidgetConfigDialogProps {
  dashboardId: string
  entry: WidgetLayoutEntry
  open: boolean
  onOpenChange: (open: boolean) => void
  onPatched?: (updated: Block) => void
}

const MAX_TEXT_MARKDOWN_CHARS = 10_000

const AGGREGATE_OPTIONS: readonly MetricsAggregate[] = ['count', 'sum', 'avg', 'min', 'max']

/**
 * Story 3.2 + 3.3 — modal dialog. Reconfigures the per-type config
 * AND the data source for List/Metrics/Calendar widgets. Text widgets
 * see the markdown editor only (no source picker).
 *
 * Per-type panels:
 *   - Text     → single textarea + char counter (10 000 cap).
 *   - List     → source picker only (no v1 config knobs).
 *   - Metrics  → source picker + aggregate select + property select
 *                (filtered to Number columns; disabled when
 *                aggregate=count).
 *   - Calendar → source picker + dateProperty select (Date columns
 *                from the chosen source).
 *
 * Save sends `{ dataSourceId, config }` only with the keys that
 * changed (object-equality on the seed). When the user only retargeted
 * the source for a Metrics / Calendar widget, `config` is omitted —
 * the server preserves the existing config (Story 3.3 AC2.3 cascade
 * rule).
 *
 * Modal (not popover) on purpose: reconfiguring is a focused,
 * blocking interaction.
 */
export function WidgetConfigDialog({
  dashboardId,
  entry,
  open,
  onOpenChange,
  onPatched,
}: WidgetConfigDialogProps) {
  const { t } = useTranslation(['dashboard', 'common'])
  const isTextKind = entry.type === 'text'

  // Source picker state.
  const [picked, setPicked] = useState<string | undefined>(
    entry.dataSourceId ?? undefined,
  )

  // Per-type local state — initialised from the seed; re-synced when
  // the entry prop changes (mirror of the Story 3.2 P4 review patch).
  const initialText = useMemo(() => parseTextConfig(entry.config), [entry.config])
  const initialMetrics = useMemo(
    () => parseMetricsConfig(entry.config),
    [entry.config],
  )
  const initialCalendar = useMemo(
    () => parseCalendarConfig(entry.config),
    [entry.config],
  )

  const [textMarkdown, setTextMarkdown] = useState(initialText.markdown)
  const [metricsAgg, setMetricsAgg] = useState<MetricsAggregate>(initialMetrics.aggregate)
  const [metricsProp, setMetricsProp] = useState<string | null>(initialMetrics.property)
  const [calendarDateProp, setCalendarDateProp] = useState<string | null>(
    initialCalendar.dateProperty,
  )

  const [submitting, setSubmitting] = useState(false)

  // Resolve the candidate columns from the SELECTED source (not from
  // the original `entry.dataSourceId` — the user may have just picked
  // a different collection in the Metrics / Calendar flow).
  const [pickedSource, setPickedSource] = useState<Block | null>(null)
  const [pickedSourceLoading, setPickedSourceLoading] = useState(false)
  // Distinguish "schema fetch failed" from "schema has no number/date
  // column". On reject, the empty-state "no number column" was misleading
  // — the database might have plenty of columns and the GraphQL fetch
  // simply failed. Surface a real retry instead. Holds the server's
  // translated wording, '' when none is known.
  const [pickedSourceError, setPickedSourceError] = useState<string | null>(null)
  const [pickedSourceRetryToken, setPickedSourceRetryToken] = useState(0)

  // Re-sync local state when the entry prop changes (cross-tab refresh).
  // GUARDED on `!open` — while the dialog is open and the user is mid-edit,
  // a sibling-widget update fans a fresh `entry` reference through
  // `parseDashboardLayout` (memoised on the parent block) and naively
  // resyncing here would wipe the in-progress markdown / aggregate /
  // dateProperty draft. The next time the dialog opens, the deps will
  // pick up the latest `entry` snapshot.
  useEffect(() => {
    if (open) return
    setPicked(entry.dataSourceId ?? undefined)
    setTextMarkdown(initialText.markdown)
    setMetricsAgg(initialMetrics.aggregate)
    setMetricsProp(initialMetrics.property)
    setCalendarDateProp(initialCalendar.dateProperty)
  }, [
    open,
    entry,
    entry.dataSourceId,
    initialText.markdown,
    initialMetrics.aggregate,
    initialMetrics.property,
    initialCalendar.dateProperty,
  ])

  // Fetch the picked source's full Block (so we can read its schema)
  // when the picker selection changes. Skip for Text widgets (no source).
  useEffect(() => {
    if (isTextKind) return
    if (!picked) {
      setPickedSource(null)
      setPickedSourceError(null)
      return
    }
    let cancelled = false
    setPickedSourceLoading(true)
    setPickedSourceError(null)
    getBlockGql(picked)
      .then((b) => {
        if (cancelled) return
        setPickedSource(b)
      })
      .catch((err) => {
        if (cancelled) return
        setPickedSource(null)
        setPickedSourceError(apiErrorMessage(err, 'dashboard') ?? '')
      })
      .finally(() => {
        if (cancelled) return
        setPickedSourceLoading(false)
      })
    return () => {
      cancelled = true
    }
  }, [isTextKind, picked, pickedSourceRetryToken])

  const numberColumns: Property[] = useMemo(() => {
    if (!pickedSource) return []
    const r = parseSchema(pickedSource.properties)
    return r.kind === 'ok' ? r.value.filter((p) => p.type === 'number') : []
  }, [pickedSource])

  const dateColumns: Property[] = useMemo(() => {
    if (!pickedSource) return []
    const r = parseSchema(pickedSource.properties)
    return r.kind === 'ok' ? r.value.filter((p) => p.type === 'date') : []
  }, [pickedSource])

  const dialogTitle = t(`config.title.${entry.type}`)

  const buildConfig = useCallback((): Record<string, unknown> | undefined => {
    if (entry.type === 'text') {
      // Always include markdown — Text widgets always have a config.
      if (textMarkdown === initialText.markdown) return undefined
      return { markdown: textMarkdown }
    }
    if (entry.type === 'list') {
      return undefined // No per-widget config in 3.3.
    }
    if (entry.type === 'metrics') {
      const target: { aggregate: MetricsAggregate; property: string | null } = {
        aggregate: metricsAgg,
        property: metricsAgg === 'count' ? null : metricsProp,
      }
      if (
        target.aggregate === initialMetrics.aggregate &&
        target.property === initialMetrics.property
      ) {
        return undefined
      }
      return target
    }
    if (entry.type === 'calendar') {
      if (calendarDateProp === initialCalendar.dateProperty) return undefined
      return { dateProperty: calendarDateProp }
    }
    return undefined
  }, [
    entry.type,
    textMarkdown,
    initialText.markdown,
    metricsAgg,
    metricsProp,
    initialMetrics.aggregate,
    initialMetrics.property,
    calendarDateProp,
    initialCalendar.dateProperty,
  ])

  const buildSourceField = useCallback((): { changed: boolean; value: string | null } => {
    if (isTextKind) return { changed: false, value: null }
    const next = picked ?? null
    return { changed: next !== entry.dataSourceId, value: next }
  }, [entry.dataSourceId, isTextKind, picked])

  const canSave: boolean = (() => {
    if (entry.type === 'text') {
      return (
        textMarkdown.length <= MAX_TEXT_MARKDOWN_CHARS &&
        textMarkdown !== initialText.markdown
      )
    }
    if (!picked) return false
    const cfg = buildConfig()
    const src = buildSourceField()
    if (!cfg && !src.changed) return false
    if (entry.type === 'metrics' && metricsAgg !== 'count' && !metricsProp) return false
    return true
  })()

  const handleSave = useCallback(async () => {
    if (submitting) return
    if (!canSave) return
    setSubmitting(true)
    const cfg = buildConfig()
    const src = buildSourceField()
    const body: { dataSourceId?: string | null; config?: Record<string, unknown> } = {}
    if (src.changed) body.dataSourceId = src.value
    if (cfg) body.config = cfg
    try {
      const updated = await patchWidget(dashboardId, entry.id, body)
      onPatched?.(updated)
      toast.success(t('config.updated'))
      onOpenChange(false)
    } catch (err) {
      if (err instanceof ApiError) {
        switch (err.code) {
          case 'VALIDATION_ERROR_WIDGET_DATA_SOURCE_INVALID':
            toast.error(t('source.gone'))
            break
          case 'VALIDATION_ERROR_WIDGET_DATA_SOURCE_TYPE': {
            // The same code is intentionally re-used by `widget_service`
            // for two distinct cases (see widget_service.rs:235-239):
            //   1) source target is not a Collection block (a Page was
            //      passed to a List/Metrics/Calendar widget).
            //   2) source target IS a Collection but the picked column
            //      is the wrong PropertyType (Metrics on Text, Calendar
            //      on Select, etc.). Differentiate the toast on the raw
            //      message needle so the user knows what to fix.
            const msg = err.message ?? ''
            if (/is not a number column/i.test(msg)) {
              toast.error(t('config.pickNumberColumn'))
            } else if (/is not a date column/i.test(msg)) {
              toast.error(t('config.pickDateColumn'))
            } else {
              toast.error(t('source.notDatabase'))
            }
            break
          }
          case 'VALIDATION_ERROR_WIDGET_CONFIG_TEXT':
            toast.error(t('config.textTooLong'))
            break
          case 'VALIDATION_ERROR_WIDGET_CONFIG_METRICS':
            toast.error(t('config.numberColumnMissing'))
            break
          case 'VALIDATION_ERROR_WIDGET_CONFIG_CALENDAR':
            toast.error(t('config.dateColumnMissing'))
            break
          case 'VALIDATION_ERROR_WIDGET_NOT_FOUND':
            toast.error(t('frame.alreadyRemoved'))
            onOpenChange(false)
            break
          default:
            toast.error(apiErrorMessage(err, 'dashboard') ?? t('config.updateFailed'), {
              duration: Infinity,
            })
        }
      } else {
        toast.error(apiErrorMessage(err, 'dashboard') ?? t('config.updateFailed'), {
          duration: Infinity,
        })
      }
    } finally {
      setSubmitting(false)
    }
  }, [
    buildConfig,
    buildSourceField,
    canSave,
    dashboardId,
    entry.id,
    onOpenChange,
    onPatched,
    submitting,
    t,
  ])

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent aria-label={dialogTitle} className="sm:max-w-md">
        <DialogHeader>
          <DialogTitle>{dialogTitle}</DialogTitle>
        </DialogHeader>
        <div className="flex flex-col gap-3 py-2">
          {/* Source picker (List / Metrics / Calendar). Hidden for Text. */}
          {!isTextKind && (
            <CollectionListPicker value={picked} onSelect={setPicked} autoFocus={false} />
          )}

          {/* Text panel. */}
          {entry.type === 'text' && (
            <div className="flex flex-col gap-1">
              <label htmlFor="widget-text-markdown" className="text-xs font-medium">
                {t('config.markdownLabel')}
              </label>
              <textarea
                id="widget-text-markdown"
                value={textMarkdown}
                onChange={(e) => setTextMarkdown(e.target.value)}
                rows={8}
                className="resize-y rounded border border-input bg-background px-2 py-1 text-sm focus:outline-none focus:ring-1 focus:ring-ring"
              />
              <div className="flex items-center justify-between text-[11px] text-muted-foreground">
                <span>{t('config.markdownHint')}</span>
                <span data-testid="text-char-counter">
                  {textMarkdown.length} / {MAX_TEXT_MARKDOWN_CHARS}
                </span>
              </div>
              {textMarkdown.length > MAX_TEXT_MARKDOWN_CHARS && (
                <p className="text-[11px] text-destructive" role="alert">
                  {t('config.textOverLimit', { max: MAX_TEXT_MARKDOWN_CHARS })}
                </p>
              )}
            </div>
          )}

          {/* Metrics panel. */}
          {entry.type === 'metrics' && (
            <div className="flex flex-col gap-2">
              <div className="flex flex-col gap-1">
                <label htmlFor="widget-metrics-aggregate" className="text-xs font-medium">
                  {t('config.aggregateLabel')}
                </label>
                <select
                  id="widget-metrics-aggregate"
                  value={metricsAgg}
                  onChange={(e) => {
                    const next = e.target.value as MetricsAggregate
                    setMetricsAgg(next)
                    if (next === 'count') setMetricsProp(null)
                  }}
                  className="rounded border border-input bg-background px-2 py-1 text-sm focus:outline-none focus:ring-1 focus:ring-ring"
                >
                  {AGGREGATE_OPTIONS.map((agg) => (
                    <option key={agg} value={agg}>
                      {t(`aggregate.${agg}`)}
                    </option>
                  ))}
                </select>
              </div>
              <div className="flex flex-col gap-1">
                <label htmlFor="widget-metrics-property" className="text-xs font-medium">
                  {t('config.propertyLabel')}
                </label>
                <select
                  id="widget-metrics-property"
                  value={metricsProp ?? ''}
                  disabled={metricsAgg === 'count'}
                  onChange={(e) => setMetricsProp(e.target.value || null)}
                  className="rounded border border-input bg-background px-2 py-1 text-sm focus:outline-none focus:ring-1 focus:ring-ring disabled:opacity-60"
                >
                  <option value="">{t('config.pickNumberOption')}</option>
                  {numberColumns.map((p) => (
                    <option key={p.name} value={p.name}>
                      {p.name}
                    </option>
                  ))}
                </select>
                {pickedSourceError !== null && (
                  <p className="flex items-center gap-2 text-[11px] text-destructive" role="alert">
                    <span>
                      {pickedSourceError
                        ? `${t('config.schemaFailed')} ${pickedSourceError}`
                        : t('config.schemaFailed')}
                    </span>
                    <button
                      type="button"
                      onClick={() => setPickedSourceRetryToken((n) => n + 1)}
                      className="rounded border border-input px-1.5 py-0.5 hover:bg-muted"
                    >
                      {t('common:actions.retry')}
                    </button>
                  </p>
                )}
                {pickedSourceError === null &&
                  metricsAgg !== 'count' &&
                  !pickedSourceLoading &&
                  numberColumns.length === 0 && (
                    <p className="text-[11px] text-muted-foreground">
                      {t('config.noNumberColumn')}
                    </p>
                  )}
              </div>
            </div>
          )}

          {/* Calendar panel. */}
          {entry.type === 'calendar' && (
            <div className="flex flex-col gap-1">
              <label htmlFor="widget-calendar-date" className="text-xs font-medium">
                {t('config.dateColumnLabel')}
              </label>
              <select
                id="widget-calendar-date"
                value={calendarDateProp ?? ''}
                onChange={(e) => setCalendarDateProp(e.target.value || null)}
                className="rounded border border-input bg-background px-2 py-1 text-sm focus:outline-none focus:ring-1 focus:ring-ring"
              >
                <option value="">{t('config.autoPickOption')}</option>
                {dateColumns.map((p) => (
                  <option key={p.name} value={p.name}>
                    {p.name}
                  </option>
                ))}
              </select>
              {pickedSourceError !== null && (
                <p className="flex items-center gap-2 text-[11px] text-destructive" role="alert">
                  <span>
                    {pickedSourceError
                      ? `${t('config.schemaFailed')} ${pickedSourceError}`
                      : t('config.schemaFailed')}
                  </span>
                  <button
                    type="button"
                    onClick={() => setPickedSourceRetryToken((n) => n + 1)}
                    className="rounded border border-input px-1.5 py-0.5 hover:bg-muted"
                  >
                    {t('common:actions.retry')}
                  </button>
                </p>
              )}
              {pickedSourceError === null && !pickedSourceLoading && dateColumns.length === 0 && (
                <p className="text-[11px] text-muted-foreground">
                  {t('config.noDateColumn')}
                </p>
              )}
            </div>
          )}
        </div>
        <DialogFooter>
          <Button
            type="button"
            variant="ghost"
            onClick={() => onOpenChange(false)}
            disabled={submitting}
          >
            {t('common:actions.cancel')}
          </Button>
          <Button
            type="button"
            onClick={() => void handleSave()}
            disabled={submitting || !canSave}
          >
            {t('common:actions.save')}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  )
}
