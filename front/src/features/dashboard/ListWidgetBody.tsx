import { memo, useCallback, useMemo } from 'react'
import { Link, useNavigate } from 'react-router'
import { useTranslation } from 'react-i18next'
import { Checkbox } from '@/components/ui/checkbox'
import { Skeleton } from '@/components/ui/skeleton'
import { toast } from 'sonner'
import { OPTION_COLOR_CLASSES, ORPHAN_CHIP_CLASSES } from '@/features/database/optionColors'
import { parseSchema } from '@/features/database/schema'
import { saveEntryValues } from '@/features/offline/writes'
import { createEntry } from '@/lib/api'
import { deviceCreateEntry, deviceMay, deviceWallActive } from '@/lib/offline/deviceVault'
import type { Block, Property, WidgetLayoutEntry } from '@/lib/types'
import { blockTitle, cn } from '@/lib/utils'
import { apiErrorMessage } from '@/lib/errorMessages'
import { clearValue, dayKeyOf, formatDayKey, storedValue } from './entryValues'
import { QuickAddInput } from './QuickAddInput'
import { useSourceEntries } from './useSourceEntries'
import { DatabaseGone, LoadFailed, StaleNote } from './WidgetNotices'

interface ListWidgetBodyProps {
  entry: WidgetLayoutEntry
  /** The resolved data source `Block` (or `null` when missing /
   * soft-deleted). The frame already shows the source label; the body
   * needs the block to know whether to render the "Database not found"
   * empty state. */
  dataSource: Block | null
  /** Story 3.6 — when true, list row click navigation is suppressed
   * (mirror of CalendarWidgetBody chip nav suppress) and the
   * `<QuickAddInput>` gains a `min-h-[66px]` floor so the touch
   * target meets the 66 px wall standard. Default `false`. */
  wallMode?: boolean
  /** access/register-devices — a read-only wall display: no quick-add
   *  input, the server would refuse the entry. Default `false`. */
  readOnly?: boolean
}

/** Hard cap on visible rows. A widget is a glance affordance: past it,
 *  "See all" opens the database. */
const MAX_VISIBLE_ROWS = 20

/**
 * The newest entries of a database, each with its status and its date (the
 * first column of each kind), and a box to tick when the database has a
 * checkbox column. One unit wide, a row keeps only the date, or the status
 * without one. One row high, there is only room for an entry.
 *
 * Wrapped in `React.memo` so the grid's frequent re-renders (drag and
 * resize) do not reach it.
 */
function ListWidgetBodyImpl({
  entry,
  dataSource,
  wallMode = false,
  readOnly = false,
}: ListWidgetBodyProps) {
  const { t } = useTranslation(['dashboard', 'common'])
  const navigate = useNavigate()
  const sourceId = dataSource ? entry.dataSourceId : null
  const { entries, error, refetch, replace } = useSourceEntries(sourceId)

  const { checkbox, date, status } = useMemo(() => {
    const parsed = dataSource ? parseSchema(dataSource.properties) : null
    const columns = parsed?.kind === 'ok' ? parsed.value : []
    return {
      checkbox: columns.find((p) => p.type === 'boolean' && !p.protection),
      date: columns.find((p) => p.type === 'date'),
      status: columns.find((p) => p.type === 'select'),
    }
  }, [dataSource])

  const handleQuickAdd = useCallback(
    async (title: string) => {
      if (!sourceId) return
      // No optimistic insert AND no explicit refetch — the realtime
      // subscription fans the new entry back within ~1 s, AND chaining
      // an explicit refetch in the same await would re-throw refetch
      // failures up to <QuickAddInput>, which then catches them and
      // leaves the draft populated with a misleading "Failed to load"
      // toast → user retypes Enter → DOUBLE INSERT. Letting the sub
      // handle the visual update keeps the create/refetch error
      // surfaces independent.
      // platform/work-offline — a paired wall keeps what it adds
      // through a network cut, and sends it once the server is back.
      if (deviceWallActive()) {
        if ((await deviceCreateEntry(sourceId, { title })) === 'queued') toast.info(t('quickAdd.queued'))
        return
      }
      await createEntry(sourceId, { title })
    },
    [sourceId, t],
  )

  if (!dataSource) return <DatabaseGone hint={t('list.pickOtherSource')} />
  if (entries === null) {
    return error === null ? (
      <div className="flex flex-col gap-3">
        <Skeleton className="h-4 w-3/4" />
        <Skeleton className="h-4 w-2/3" />
        <Skeleton className="h-4 w-1/2" />
      </div>
    ) : (
      <LoadFailed message={error || t('widget.loadEntriesFailed')} onRetry={() => void refetch()} />
    )
  }

  const database = blockTitle(dataSource, t('common:untitledDatabase'))
  const mayTick = !readOnly && (!deviceWallActive() || deviceMay('setCells'))

  const tick = async (row: Block, column: string, checked: boolean) => {
    const values = (row.properties.values ?? {}) as Record<string, unknown>
    replace({ ...row, properties: { ...row.properties, values: { ...values, [column]: checked } } })
    try {
      await saveEntryValues(row, { [column]: checked }, { collection: dataSource })
    } catch (err) {
      replace(row)
      toast.error(apiErrorMessage(err, 'dashboard') ?? t('list.tickFailed'))
    }
  }

  // Newest first: the server lists a database oldest first, so past
  // the cap an entry just added would never show.
  const visible = [...entries]
    .sort((a, b) => Date.parse(b.createdAt) - Date.parse(a.createdAt))
    .slice(0, MAX_VISIBLE_ROWS)
  const narrow = entry.w === 1
  const short = entry.h === 1
  const rowHeight = short ? 'min-h-7' : 'min-h-9 pointer-coarse:min-h-11'

  return (
    <div className="flex h-full flex-col gap-1 overflow-hidden">
      {visible.length === 0 ? (
        <p className="my-auto text-center text-sm text-muted-foreground">{t('list.empty')}</p>
      ) : (
        <ul className="-mx-2 min-h-0 flex-1 list-none overflow-y-auto text-sm">
          {visible.map((row) => {
            const title = blockTitle(row, t('common:untitled'))
            const day = date ? dayKeyOf(clearValue(row, date.name)) : null
            const state = status ? clearValue(row, status.name) : null
            return (
              <li key={row.id} className="flex items-center rounded-md hover:bg-muted">
                {checkbox && (
                  <label className={cn('flex shrink-0 items-center pl-2 pointer-coarse:pr-1', rowHeight)}>
                    <Checkbox
                      checked={storedValue(row, checkbox.name) === true}
                      disabled={!mayTick}
                      onCheckedChange={(checked) => void tick(row, checkbox.name, checked)}
                      className="not-data-checked:border-muted-foreground"
                      aria-label={t('list.tick', { column: checkbox.name, title })}
                    />
                  </label>
                )}
                <button
                  type="button"
                  onClick={() => {
                    // The wall stays on the dashboard.
                    if (wallMode) return
                    navigate(`/page/${row.id}`)
                  }}
                  className={cn(
                    'flex min-w-0 flex-1 items-center gap-2 rounded-md px-2 text-left focus:outline-none focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-ring',
                    rowHeight,
                  )}
                >
                  {typeof row.properties.icon === 'string' && row.properties.icon ? (
                    <span aria-hidden>{row.properties.icon}</span>
                  ) : null}
                  <span className="min-w-0 flex-1 truncate">{title}</span>
                  {status && typeof state === 'string' && state && !(narrow && day) && (
                    <StatusChip column={status} value={state} />
                  )}
                  {day && (
                    <span
                      className={cn(
                        'shrink-0 text-right text-xs tabular-nums text-muted-foreground',
                        // Lines the statuses up.
                        status && !narrow && 'min-w-20',
                      )}
                    >
                      {formatDayKey(day)}
                    </span>
                  )}
                </button>
              </li>
            )
          })}
        </ul>
      )}
      {error !== null && <StaleNote onRetry={() => void refetch()} />}
      {!short && entries.length > visible.length && (
        <p className="flex shrink-0 items-center justify-between gap-2 text-xs text-muted-foreground">
          {t('list.shown', { shown: visible.length, count: entries.length })}
          {!wallMode && (
            <Link
              to={`/database/${dataSource.id}`}
              aria-label={t('list.seeAllOf', { database })}
              className="inline-flex min-h-6 items-center rounded font-medium text-foreground underline-offset-4 hover:underline focus:outline-none focus-visible:ring-2 focus-visible:ring-ring pointer-coarse:min-h-11"
            >
              {t('list.seeAll')}
            </Link>
          )}
        </p>
      )}
      {!readOnly && !short && (
        <QuickAddInput
          onCommit={handleQuickAdd}
          placeholder={t('quickAdd.placeholder')}
          ariaLabel={t('list.addAriaLabel', { database })}
          wallMode={wallMode}
        />
      )}
    </div>
  )
}

function StatusChip({ column, value }: { column: Property; value: string }) {
  const option = column.options?.find((o) => o.name === value)
  return (
    <span
      className={cn(
        'max-w-[45%] shrink-0 truncate rounded-full px-2 py-0.5 text-xs',
        option ? OPTION_COLOR_CLASSES[option.color ?? 'gray'] : ORPHAN_CHIP_CLASSES,
      )}
    >
      {value}
    </span>
  )
}

export const ListWidgetBody = memo(
  ListWidgetBodyImpl,
  // Only re-render when the entry reference / source id / wall flag
  // changes. Same shallow-stability as the entries from
  // `parseDashboardLayout` (the accessor memoises on the dashboard
  // block reference).
  (prev, next) =>
    prev.entry === next.entry &&
    (prev.dataSource?.id ?? null) === (next.dataSource?.id ?? null) &&
    (prev.wallMode ?? false) === (next.wallMode ?? false) &&
    (prev.readOnly ?? false) === (next.readOnly ?? false),
)

// Test export — internal MAX cap surfaces in test fixtures.
export const __TEST_MAX_VISIBLE_ROWS = MAX_VISIBLE_ROWS

// Defensive re-export of the non-memoised impl for tests that need to
// bypass the prop-equality check (memo would short-circuit re-renders
// with synthesised entries that share their reference).
export { ListWidgetBodyImpl as ListWidgetBodyForTest }
