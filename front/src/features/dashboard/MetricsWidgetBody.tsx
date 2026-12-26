import { memo, useMemo } from 'react'
import { useTranslation } from 'react-i18next'
import { Skeleton } from '@/components/ui/skeleton'
import { cellClearValue } from '@/lib/crypto/protect'
import { isProtected } from '@/lib/crypto/values'
import { parseMetricsConfig, type Block, type MetricsAggregate, type WidgetLayoutEntry } from '@/lib/types'
import { formatDate, formatNumber } from '@/lib/format'
import { cn } from '@/lib/utils'
import { clearValue, storedValue } from './entryValues'
import { useSourceEntries } from './useSourceEntries'
import { useToday } from './useToday'
import { DatabaseGone, LoadFailed, StaleNote } from './WidgetNotices'

interface MetricsWidgetBodyProps {
  entry: WidgetLayoutEntry
  dataSource: Block | null
  /** Text is half as big again there, rows are not. */
  wallMode?: boolean
}

/**
 * One figure computed here on every entry of the database. A count or a sum
 * also says what this month added and, with the room for it, what each of
 * the last months did. An average, a min or a max has no such history: past
 * values are not kept.
 */
function MetricsWidgetBodyImpl({ entry, dataSource, wallMode = false }: MetricsWidgetBodyProps) {
  const { t } = useTranslation(['dashboard', 'common'])
  const { entries, error, refetch } = useSourceEntries(dataSource ? entry.dataSourceId : null)
  // Renders again on a new day: "this month" follows on a screen left on.
  const today = useToday()
  const { aggregate, property } = useMemo(() => parseMetricsConfig(entry.config), [entry.config])

  if (!dataSource) return <DatabaseGone />
  if (entries === null) {
    return error === null ? (
      <div className="flex flex-col gap-2">
        <Skeleton className="h-9 w-24" />
        <Skeleton className="h-3 w-16" />
      </div>
    ) : (
      <LoadFailed message={error || t('widget.loadEntriesFailed')} onRetry={() => void refetch()} />
    )
  }

  const value = computeAggregate(entries, aggregate, property)
  const caption =
    aggregate === 'count'
      ? t('metrics.caption.count')
      : property
        ? t(`metrics.caption.${aggregate}`, { property })
        : t(`metrics.captionEntries.${aggregate}`)
  const leftOut = property
    ? entries.filter((e) => {
        const stored = storedValue(e, property)
        return isProtected(stored) && typeof cellClearValue(stored) !== 'number'
      }).length
    : 0
  const months =
    value !== null && (aggregate === 'count' || aggregate === 'sum')
      ? addedPerMonth(entries, aggregate, property, today)
      : null

  const tight = wallMode && entry.h === 1

  return (
    <div
      className={cn('flex h-full overflow-hidden', tight ? 'items-baseline gap-3' : 'flex-col gap-1')}
      data-testid="metrics-widget-body"
    >
      <div
        className={cn('shrink-0 truncate font-semibold tabular-nums', tight ? 'text-lg leading-none' : 'text-3xl')}
      >
        {formatAggregateValue(value, aggregate)}
      </div>
      <div className={cn('truncate text-xs text-muted-foreground', !tight && 'shrink-0')}>{caption}</div>
      {months && entry.h > 1 && (
        <>
          <div className="shrink-0 truncate text-xs font-medium">
            {t('metrics.thisMonth', {
              value: formatNumber(months[months.length - 1].added, {
                maximumFractionDigits: 2,
                signDisplay: 'exceptZero',
              }),
            })}
          </div>
          <MonthBars months={months} narrow={entry.w === 1} />
        </>
      )}
      {leftOut > 0 && (
        <p className="shrink-0 text-xs text-muted-foreground">{t('metrics.leftOut', { count: leftOut })}</p>
      )}
      {error !== null && <StaleNote onRetry={() => void refetch()} />}
    </div>
  )
}

interface Month {
  start: Date
  added: number
}

const MONTHS_SHOWN = 6

/** What the entries created in each of the last months, this one last, add
 *  to the figure. */
function addedPerMonth(
  rows: Block[],
  aggregate: MetricsAggregate,
  property: string | null,
  today: string,
): Month[] {
  const [year, month] = today.split('-').map(Number)
  return Array.from({ length: MONTHS_SHOWN }, (_, i) => {
    const start = new Date(year, month - MONTHS_SHOWN + i, 1)
    const end = new Date(start.getFullYear(), start.getMonth() + 1, 1)
    const created = rows.filter((r) => {
      const at = Date.parse(r.createdAt)
      return at >= start.getTime() && at < end.getTime()
    })
    return { start, added: computeAggregate(created, aggregate, property) ?? 0 }
  })
}

/** A month that took away has no bar to stand on: nothing is drawn. */
function MonthBars({ months, narrow }: { months: Month[]; narrow: boolean }) {
  const { t } = useTranslation('dashboard')
  const top = Math.max(...months.map((m) => m.added))
  if (top <= 0 || months.some((m) => m.added < 0)) return null
  const said = months.map(
    (m) => `${formatDate(m.start, { month: 'long' })} ${formatNumber(m.added, { maximumFractionDigits: 2 })}`,
  )
  return (
    <div
      role="img"
      aria-label={t('metrics.monthsLabel', { months: said.join(', ') })}
      className="mt-auto flex h-24 min-h-0 shrink"
    >
      {months.map((m, i) => (
        <div key={i} title={said[i]} className="flex min-w-0 flex-1 flex-col gap-1">
          <div className="flex min-h-0 flex-1 items-end justify-center border-b border-border px-0.5">
            {m.added > 0 && (
              <div
                className={cn(
                  'w-full max-w-6 rounded-t-sm',
                  i === months.length - 1 ? 'bg-primary' : 'bg-muted-foreground/80',
                )}
                style={{ height: `${Math.max(4, (m.added / top) * 100)}%` }}
              />
            )}
          </div>
          <span className="truncate text-center text-xs text-muted-foreground">
            {formatDate(m.start, { month: narrow ? 'narrow' : 'short' })}
          </span>
        </div>
      ))}
    </div>
  )
}

/**
 * Pure aggregator. `count` returns the row count regardless of
 * property (per AC6.1). For sum/avg/min/max, rows where the cell is
 * not a finite number are skipped.
 */
function computeAggregate(
  rows: Block[],
  aggregate: MetricsAggregate,
  property: string | null,
): number | null {
  if (aggregate === 'count') return rows.length
  if (!property) return null
  const numeric: number[] = []
  for (const row of rows) {
    const raw = clearValue(row, property)
    if (typeof raw !== 'number' || !Number.isFinite(raw)) continue
    numeric.push(raw)
  }
  if (numeric.length === 0) return null
  switch (aggregate) {
    case 'sum':
      return numeric.reduce((a, b) => a + b, 0)
    case 'avg':
      return numeric.reduce((a, b) => a + b, 0) / numeric.length
    case 'min':
      return numeric.reduce((a, b) => Math.min(a, b))
    case 'max':
      return numeric.reduce((a, b) => Math.max(a, b))
  }
}

function formatAggregateValue(value: number | null, aggregate: MetricsAggregate): string {
  if (value === null) return '—'
  // In the language on screen. `count` is always an integer; the others
  // can have fractions, so cap at 2 decimals (typical financial precision).
  if (aggregate === 'count') {
    return formatNumber(value, { maximumFractionDigits: 0 })
  }
  return formatNumber(value, { maximumFractionDigits: 2 })
}

export const MetricsWidgetBody = memo(
  MetricsWidgetBodyImpl,
  (prev, next) =>
    prev.entry === next.entry && (prev.dataSource?.id ?? null) === (next.dataSource?.id ?? null),
)

export { MetricsWidgetBodyImpl as MetricsWidgetBodyForTest, computeAggregate as __TEST_compute }
