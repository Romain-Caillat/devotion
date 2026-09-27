import { memo, useCallback, useEffect, useMemo, useRef, useState } from 'react'
import { useTranslation } from 'react-i18next'
import { Skeleton } from '@/components/ui/skeleton'
import { listFilteredCollectionEntries } from '@/lib/api'
import { useBlockChangeSubscription } from '@/lib/useBlockChangeSubscription'
import {
  emptyViewConfig,
  parseMetricsConfig,
  type Block,
  type MetricsAggregate,
  type WidgetLayoutEntry,
} from '@/lib/types'
import { apiErrorMessage } from '@/lib/errorMessages'
import { formatNumber } from '@/lib/format'

interface MetricsWidgetBodyProps {
  entry: WidgetLayoutEntry
  dataSource: Block | null
}

/** Story 3.3 — soft cap on the v1 client-side aggregate. The server-
 *  side SQL pushdown deferred to Story 3.4 will replace this with an
 *  unbounded aggregate query, at which point the warning copy goes
 *  away. */
const SOFT_AGG_LIMIT = 1000

/**
 * Story 3.3 — Metrics widget body. Mounts → fetches the source's
 * entries via `listFilteredCollectionEntries(sourceId, EMPTY_CONFIG)`
 * → computes the configured aggregate (count/sum/avg/min/max) over
 * the fetched array, client-side. Renders one large centred number
 * with a small caption ("Sum of Amount").
 *
 * Performance posture: aggregation is client-side at v1 (the perf
 * pass deferred to Story 3.4 introduces a server-side
 * `dashboardData(id)` resolver with SQL pushdown). Collections > 1000
 * entries surface a "first 1000" warning so the user knows the count
 * isn't authoritative until 3.4 lands.
 */
function MetricsWidgetBodyImpl({ entry, dataSource }: MetricsWidgetBodyProps) {
  const { t } = useTranslation(['dashboard', 'common'])
  const [entries, setEntries] = useState<Block[] | null>(null)
  // The server's translated wording for a failed fetch, '' when none is
  // known (the generic text is picked at render, in the current language).
  const [error, setError] = useState<string | null>(null)
  const refetchSeq = useRef(0)
  const mountedRef = useRef(true)

  useEffect(() => {
    mountedRef.current = true
    return () => {
      mountedRef.current = false
    }
  }, [])

  const sourceId = entry.dataSourceId
  const cfg = useMemo(() => parseMetricsConfig(entry.config), [entry.config])

  const refetchEntries = useCallback(async () => {
    if (!sourceId) return
    const seq = ++refetchSeq.current
    try {
      const list = await listFilteredCollectionEntries(sourceId, emptyViewConfig())
      if (!mountedRef.current || seq !== refetchSeq.current) return
      setEntries(list)
      setError(null)
    } catch (err) {
      if (!mountedRef.current || seq !== refetchSeq.current) return
      setError(apiErrorMessage(err, 'dashboard') ?? '')
    }
  }, [sourceId])

  const dataSourceAlive = dataSource !== null
  useEffect(() => {
    if (!sourceId || !dataSourceAlive) return
    setEntries(null)
    setError(null)
    void refetchEntries()
  }, [sourceId, dataSourceAlive, refetchEntries])

  useBlockChangeSubscription(
    useCallback(
      (event) => {
        if (!sourceId) return
        if (event.collectionId !== sourceId) return
        if (event.blockType !== 'page') return
        void refetchEntries()
      },
      [sourceId, refetchEntries],
    ),
  )

  // ---- Soft-deleted source guard ----
  if (!dataSource) {
    return (
      <div className="flex h-full flex-col items-center justify-center gap-2 text-center text-xs text-muted-foreground">
        <p>{t('widget.databaseNotFound')}</p>
      </div>
    )
  }

  // ---- Loading ----
  if (entries === null && error === null) {
    return (
      <div className="flex h-full flex-col items-center justify-center gap-2">
        <Skeleton className="h-10 w-24" />
        <Skeleton className="h-3 w-16" />
      </div>
    )
  }

  // ---- Error ----
  if (error !== null) {
    return (
      <div className="flex h-full flex-col items-center justify-center gap-1 text-center text-xs">
        <p role="alert" className="text-destructive">
          {error || t('widget.loadEntriesFailed')}
        </p>
        <button
          type="button"
          onClick={() => void refetchEntries()}
          className="rounded border border-input px-2 py-0.5 hover:bg-muted"
        >
          {t('common:actions.retry')}
        </button>
      </div>
    )
  }

  // ---- Aggregate ----
  const all = entries ?? []
  const truncated = all.length > SOFT_AGG_LIMIT
  const sample = truncated ? all.slice(0, SOFT_AGG_LIMIT) : all

  // `count` returns the raw row count (not affected by truncation —
  // `entries.length` reflects what the resolver returned). `sum` over a
  // truncated sample is at least a known lower bound of the real sum.
  // BUT `min`/`max`/`avg` over the first 1000 rows are factually
  // misleading: the global extremum / average can sit in the unread
  // tail. Render `'—'` for those three when truncated, with a clearer
  // warning copy. Fixes review SHOULD finding S3.
  const aggregateUnreliableWhenTruncated =
    cfg.aggregate === 'min' || cfg.aggregate === 'max' || cfg.aggregate === 'avg'
  const value =
    truncated && aggregateUnreliableWhenTruncated
      ? null
      : computeAggregate(sample, cfg.aggregate, cfg.property)
  const formatted = formatAggregateValue(value, cfg.aggregate)
  const caption =
    cfg.aggregate === 'count'
      ? t('metrics.caption.count')
      : cfg.property
        ? t(`metrics.caption.${cfg.aggregate}`, { property: cfg.property })
        : t(`metrics.captionEntries.${cfg.aggregate}`)
  const truncationWarning = truncated
    ? aggregateUnreliableWhenTruncated
      ? t('metrics.tooMany')
      : t('metrics.firstN', { limit: SOFT_AGG_LIMIT })
    : null

  return (
    <div
      className="flex h-full flex-col items-center justify-center gap-1 text-center"
      data-testid="metrics-widget-body"
    >
      <div className="text-4xl font-bold">{formatted}</div>
      <div className="text-xs uppercase text-muted-foreground">{caption}</div>
      {truncationWarning && (
        <div className="text-[10px] text-muted-foreground">{truncationWarning}</div>
      )}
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
  const lower = property.toLowerCase()
  const numeric: number[] = []
  for (const row of rows) {
    const values = (row.properties.values ?? {}) as Record<string, unknown>
    let raw: unknown = undefined
    // Case-insensitive lookup mirroring the server-side `find_property`
    // posture (Story 2.4 / 2.5 precedent).
    for (const [k, v] of Object.entries(values)) {
      if (k.toLowerCase() === lower) {
        raw = v
        break
      }
    }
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
      return Math.min(...numeric)
    case 'max':
      return Math.max(...numeric)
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
