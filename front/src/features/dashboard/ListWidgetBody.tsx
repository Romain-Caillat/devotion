import { memo, useCallback, useEffect, useRef, useState } from 'react'
import { useNavigate } from 'react-router'
import { useTranslation } from 'react-i18next'
import { Skeleton } from '@/components/ui/skeleton'
import { toast } from 'sonner'
import { createEntry, listFilteredCollectionEntries } from '@/lib/api'
import { deviceCreateEntry, deviceWallActive } from '@/lib/offline/deviceVault'
import { useBlockChangeSubscription } from '@/lib/useBlockChangeSubscription'
import { emptyViewConfig, type Block, type WidgetLayoutEntry } from '@/lib/types'
import { blockTitle } from '@/lib/utils'
import { apiErrorMessage } from '@/lib/errorMessages'
import { QuickAddInput } from './QuickAddInput'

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

/** Hard cap on visible rows. A widget is a glance affordance — past
 *  20 rows the user should tap into the source database. Story 3.4's
 *  perf pass + saved-views (J4) will revisit pagination if needed. */
const MAX_VISIBLE_ROWS = 20

/**
 * Story 3.3 — List widget body. Mounts → fetches up to 20 most-recent
 * entries from the source collection (Story 2.4
 * `listFilteredCollectionEntries` fast-path on the empty config) →
 * renders a scrollable `<ul>` of clickable rows + a `<QuickAddInput>`
 * at the bottom. Per-source realtime subscription refetches on any
 * `page` UPDATE inside the source collection (mirror of Story 2.6
 * `CalendarView.tsx:166-178` filter shape).
 *
 * Failure modes:
 * - `dataSource === null` → "Database not found" empty state.
 * - Mount fetch fails → `role="alert"` + Retry button.
 * - `createEntry` fails → handled by `<QuickAddInput>` inline error.
 *
 * Wrapped in `React.memo` keyed on `(entry, dataSource?.id)` so the
 * parent grid's frequent re-renders (Story 3.4 drag/resize ticks) do
 * not re-render unrelated bodies.
 */
function ListWidgetBodyImpl({
  entry,
  dataSource,
  wallMode = false,
  readOnly = false,
}: ListWidgetBodyProps) {
  const { t } = useTranslation(['dashboard', 'common'])
  const navigate = useNavigate()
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

  // Mount-fetch + refetch on subscription event. Effect keyed on
  // sourceId so re-targeting the widget (PATCH dataSourceId) re-fetches
  // against the new collection. Skip the fetch when the parent told us
  // the source is null (soft-deleted between layout read and `blocksByIds`
  // resolution) — the empty-state branch below handles the UX without
  // burning a round-trip on a dead collection.
  const dataSourceAlive = dataSource !== null
  useEffect(() => {
    if (!sourceId || !dataSourceAlive) return
    setEntries(null)
    setError(null)
    void refetchEntries()
  }, [sourceId, dataSourceAlive, refetchEntries])

  // Per-source realtime subscription. The `event.collectionId` field
  // (Story 2.9) lets us filter at the client edge without re-fetching
  // every open widget on every cross-database write.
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

  // ---- Soft-deleted source guard ----
  if (!dataSource) {
    return (
      <div className="flex h-full flex-col items-center justify-center gap-2 text-center text-xs text-muted-foreground">
        <p>{t('widget.databaseNotFound')}</p>
        <p>{t('list.pickOtherSource')}</p>
      </div>
    )
  }

  // ---- Loading ----
  if (entries === null && error === null) {
    return (
      <div className="flex flex-col gap-2">
        <Skeleton className="h-4 w-3/4" />
        <Skeleton className="h-4 w-2/3" />
        <Skeleton className="h-4 w-1/2" />
      </div>
    )
  }

  // ---- Error ----
  if (error !== null) {
    return (
      <div className="flex flex-col items-start gap-2 text-xs">
        <p role="alert" className="text-destructive">
          {error || t('widget.loadEntriesFailed')}
        </p>
        <button
          type="button"
          onClick={() => void refetchEntries()}
          className="rounded border border-input px-2 py-0.5 text-xs hover:bg-muted"
        >
          {t('common:actions.retry')}
        </button>
      </div>
    )
  }

  // ---- Data ----
  // Newest first: the server lists a database oldest first, so past
  // the cap an entry just added would never show.
  const visible = [...(entries ?? [])]
    .sort((a, b) => Date.parse(b.createdAt) - Date.parse(a.createdAt))
    .slice(0, MAX_VISIBLE_ROWS)

  return (
    <div className="flex h-full flex-col gap-2 overflow-hidden">
      {visible.length === 0 ? (
        <p className="text-center text-xs text-muted-foreground">{t('list.empty')}</p>
      ) : (
        <ul className="flex-1 list-none space-y-1 overflow-y-auto text-sm">
          {visible.map((row) => (
            <li key={row.id}>
              <button
                type="button"
                onClick={() => {
                  // Story 3.6 — wall mode suppresses row-click
                  // navigation. The list body stays interactive only
                  // through `<QuickAddInput>` (write-into-the-list);
                  // navigating to `/page/{id}` would break the
                  // ambient promise. Mirror of CalendarWidgetBody.
                  if (wallMode) return
                  navigate(`/page/${row.id}`)
                }}
                className="flex w-full items-center gap-1 rounded px-2 py-1 text-left hover:bg-muted focus:outline-none focus:ring-1 focus:ring-ring"
              >
                {typeof row.properties.icon === 'string' && row.properties.icon ? (
                  <span aria-hidden className="text-xs">
                    {row.properties.icon as string}
                  </span>
                ) : null}
                <span className="truncate">{blockTitle(row, t('common:untitled'))}</span>
              </button>
            </li>
          ))}
        </ul>
      )}
      {!readOnly && (
        <QuickAddInput
          onCommit={handleQuickAdd}
          placeholder={t('quickAdd.placeholder')}
          ariaLabel={t('list.addAriaLabel', {
            database: blockTitle(dataSource, t('common:untitledDatabase')),
          })}
          wallMode={wallMode}
        />
      )}
    </div>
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
