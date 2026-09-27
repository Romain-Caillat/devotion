import type { ReactNode } from 'react'
import { useCallback, useEffect, useMemo, useRef, useState } from 'react'
import { useNavigate } from 'react-router'
import { toast } from 'sonner'
import { Plus } from 'lucide-react'
import {
  createEntry,
  listFilteredCollectionEntries,
  updateViewConfig,
} from '@/lib/api'
import { useBlockChangeSubscription } from '@/lib/useBlockChangeSubscription'
import { useDebouncedEffect } from '@/lib/useDebouncedEffect'
import {
  parseViewConfig,
  type Block,
  type Property,
  type ViewConfig,
} from '@/lib/types'
import { blockTitle, errorMessage } from '@/lib/utils'
import { Skeleton } from '@/components/ui/skeleton'
import { parseSchema, rollupSourceIds } from './schema'
import { DatabaseToolbar } from './DatabaseToolbar'
import { ActiveFilterChips } from './ActiveFilterChips'
import { PropertyEditor } from './PropertyEditor'
import { GalleryCard } from './GalleryCard'
import { useEntryActions } from './useEntryActions'

interface GalleryViewProps {
  collection: Block
  /** Story 2.9: parent-owned view block for this viewType. */
  viewBlock: Block
  onCollectionUpdated: (block: Block) => void
  /** `databases/manage-named-views` — the strip of named views,
   *  owned by `DatabaseView` and rendered at the head of the toolbar. */
  viewTabs?: ReactNode
  /** Story 2.9: bubble PATCH-success blocks back to the parent's cache. */
  onViewBlockChanged?: (updated: Block) => void
  /** Pushes a freshly-created entry into App.tsx's global `pages`
   *  state so Breadcrumbs / sidebar reflect the new block before the
   *  realtime subscription catches up. */
  onEntryCreated?: (entry: Block) => void
  /** Story 4.4 — read-only guest surface. */
  readOnly?: boolean
  /** `databases/nest-in-pages` — renders without page chrome (frame,
   *  bounded height, big title) when true, for the in-page nested
   *  surface. */
  embedded?: boolean
  /** `databases/nest-in-pages` — extra control rendered in the title row
   *  next to the toolbar (the host page's "open as full page" link).
   *  Placed here rather than absolutely positioned by the host so it
   *  cannot overlap the toolbar buttons. */
  titleAction?: ReactNode
}

/** Sentinel for the "missing / null / empty" bucket key. A `Symbol`
 *  rather than the literal `'(no value)'` so a real Select option
 *  named "(no value)" cannot collide with the empty bucket. */
const NO_VALUE_KEY: unique symbol = Symbol('gallery.no-value')

interface GroupBucket {
  /** Stable React key — canonical option name for known options,
   *  raw string for orphans, `'__no_value__'` for missing values. */
  key: string
  /** Visible heading text. */
  label: string
  entries: Block[]
}

/**
 * Story 2.7 — Gallery view. Same data flow as Calendar / Kanban
 * (default view, filtered entries, debounced PATCH, realtime
 * subscription); different rendering (responsive card grid with
 * cover image + title + up to 3 property previews per card).
 *
 * `groupBy` is optional and Select-typed (same rule as Table).
 * When set, cards split into sections per option value; when null,
 * cards render in one flat grid.
 *
 * Cover image is read from each entry's `properties.cover` (set by
 * the full-page editor's `PageCover`). No per-view config field.
 */
export function GalleryView({
  collection,
  viewBlock,
  onCollectionUpdated,
  viewTabs,
  onViewBlockChanged,
  onEntryCreated,
  readOnly = false,
  embedded = false,
  titleAction,
}: GalleryViewProps) {
  const schemaResult = useMemo(
    () => parseSchema(collection.properties),
    [collection.properties],
  )
  // compute-columns — refetch when a database our rollups read changes.
  const rollupSources = useMemo(
    () => (schemaResult.kind === 'ok' ? rollupSourceIds(schemaResult.value) : new Set<string>()),
    [schemaResult],
  )

  // Story 2.9 — viewBlock is parent-owned. Seed local viewConfig
  // from the prop; re-seed on prop change unless localDirty.
  const [viewConfig, setViewConfig] = useState<ViewConfig>(() => {
    const parsed = parseViewConfig(viewBlock.properties)
    return { ...parsed, viewType: 'gallery' }
  })

  const [entries, setEntries] = useState<Block[]>([])
  const [loadingEntries, setLoadingEntries] = useState(true)
  const [entriesError, setEntriesError] = useState<string | null>(null)

  const [isCreating, setIsCreating] = useState(false)
  const [announcement, setAnnouncement] = useState('')

  const localDirty = useRef(false)
  const mountedRef = useRef(true)
  useEffect(() => {
    mountedRef.current = true
    return () => {
      mountedRef.current = false
    }
  }, [])

  const navigate = useNavigate()

  /** Entry point for user-initiated config edits (toolbar popovers,
   *  chip removal). Marks the config as dirty so the debounced PATCH
   *  can fire. */
  const userChangeViewConfig = useCallback((next: ViewConfig) => {
    localDirty.current = true
    setViewConfig(next)
  }, [])

  // Story 2.9 — sync local viewConfig from parent-pushed viewBlock.
  useEffect(() => {
    if (localDirty.current) return
    const parsed = parseViewConfig(viewBlock.properties)
    setViewConfig({ ...parsed, viewType: 'gallery' })
  }, [viewBlock])

  // Bug D guard from Story 2.4 — newest refetch wins.
  const refetchSeq = useRef(0)

  const refetchEntries = useCallback(async () => {
    const seq = ++refetchSeq.current
    try {
      const list = await listFilteredCollectionEntries(collection.id, viewConfig)
      if (!mountedRef.current) return
      if (seq !== refetchSeq.current) return
      setEntries(list)
      setEntriesError(null)
      // A previous refetch may have surfaced a persistent toast — dismiss
      // it explicitly on success so it doesn't outlive the error state.
      toast.dismiss('gallery-entries-error')
    } catch (err) {
      if (!mountedRef.current) return
      if (seq !== refetchSeq.current) return
      const msg = errorMessage(err, 'Failed to load entries')
      setEntriesError(msg)
      toast.error(msg, { id: 'gallery-entries-error', duration: Infinity })
    } finally {
      if (mountedRef.current && seq === refetchSeq.current) setLoadingEntries(false)
    }
  }, [collection.id, viewConfig])

  const entryActions = useEntryActions({
    readOnly,
    setEntries,
    refetchSeqRef: refetchSeq,
    refetchEntries,
  })

  // Dismiss the persistent error toast on unmount so it does not
  // outlive the Gallery view (e.g. when the user navigates away).
  useEffect(() => {
    return () => {
      toast.dismiss('gallery-entries-error')
    }
  }, [])

  // Story 2.9 — debounce GET fetches at 200ms.
  useDebouncedEffect(
    () => {
      void refetchEntries()
    },
    [refetchEntries],
    200,
  )

  useBlockChangeSubscription(
    useCallback(
      (event) => {
        // Story 2.9 — filter at the client edge; closes the N×M fan-out.
        if (
          event.collectionId &&
          event.collectionId !== collection.id &&
          !rollupSources.has(event.collectionId)
        )
          return
        if (event.blockType === 'page') {
          if (localDirty.current) return
          void refetchEntries()
        }
      },
      [collection.id, refetchEntries, rollupSources],
    ),
  )

  // --- Debounced persistence of view-config edits ---
  useDebouncedEffect(
    () => {
      if (!localDirty.current) return
      updateViewConfig(viewBlock.id, viewConfig)
        .then((updated) => {
          onViewBlockChanged?.(updated)
          localDirty.current = false
        })
        .catch((err) => {
          toast.error(errorMessage(err, 'Failed to save view config'), {
            id: 'view-config-error',
          })
        })
    },
    [viewConfig, viewBlock, onViewBlockChanged],
    400,
    { flushOnUnmount: true },
  )

  // Schema may be malformed; fall back to an empty array so the
  // hooks below stay unconditional (rules-of-hooks). The actual
  // "schema malformed" branch returns AFTER all hooks have run.
  const schema: Property[] = schemaResult.kind === 'ok' ? schemaResult.value : []

  // Resolve groupBy → Select property if compatible.
  const groupProperty: Property | null = (() => {
    if (!viewConfig.groupBy) return null
    const found = schema.find(
      (p) =>
        p.name.toLowerCase() === viewConfig.groupBy!.toLowerCase() &&
        p.type === 'select',
    )
    return found ?? null
  })()

  // Bucket entries by group value when groupBy is active. Memoized
  // so unrelated state updates (announcement, isCreating) don't
  // re-bucket the entries list on every render.
  const groupedEntries = useMemo<GroupBucket[] | null>(() => {
    if (!groupProperty) return null
    // Map keyed by canonical-cased option name; missing values land
    // under the NO_VALUE_KEY symbol so a real option literally named
    // "(no value)" cannot collide with the empty bucket.
    const buckets = new Map<string | typeof NO_VALUE_KEY, Block[]>()
    // Lowercase → canonical option name for case-insensitive matching
    // (parity with Kanban: legacy entries persisted with a different
    // casing of the option name should consolidate into the canonical
    // bucket, not produce orphan sections).
    const optionByLower = new Map<string, string>()
    for (const opt of groupProperty.options ?? []) {
      optionByLower.set(opt.name.toLowerCase(), opt.name)
    }
    for (const entry of entries) {
      const values =
        typeof entry.properties.values === 'object' && entry.properties.values !== null
          ? (entry.properties.values as Record<string, unknown>)
          : {}
      const raw = values[groupProperty.name]
      let key: string | typeof NO_VALUE_KEY
      if (raw == null) {
        key = NO_VALUE_KEY
      } else if (typeof raw === 'string') {
        if (raw.length === 0) {
          key = NO_VALUE_KEY
        } else {
          // Map back to the canonical option-name casing when
          // possible; otherwise keep the raw string (orphan bucket).
          key = optionByLower.get(raw.toLowerCase()) ?? raw
        }
      } else {
        // Legacy / non-string values (number, boolean) — coerce so
        // they bucket together rather than all collapsing into the
        // empty bucket.
        key = String(raw)
      }
      const arr = buckets.get(key) ?? []
      arr.push(entry)
      buckets.set(key, arr)
    }
    // Order: schema option order first, then any extra (orphan)
    // keys, then the (no value) bucket last.
    const result: GroupBucket[] = []
    const seen = new Set<string | typeof NO_VALUE_KEY>()
    for (const opt of groupProperty.options ?? []) {
      if (buckets.has(opt.name)) {
        result.push({ key: opt.name, label: opt.name, entries: buckets.get(opt.name)! })
        seen.add(opt.name)
      }
    }
    for (const [key, arr] of buckets.entries()) {
      if (key === NO_VALUE_KEY) continue
      if (!seen.has(key)) result.push({ key: key as string, label: key as string, entries: arr })
    }
    if (buckets.has(NO_VALUE_KEY)) {
      result.push({
        key: '__no_value__',
        label: '(no value)',
        entries: buckets.get(NO_VALUE_KEY)!,
      })
    }
    return result
  }, [entries, groupProperty])

  // Announce group changes to SR users (AC12 / Task 9.4 — both
  // "Created entry" AND "Group {name}: {N} entries" announcements).
  useEffect(() => {
    if (!groupedEntries || groupedEntries.length === 0) return
    setAnnouncement(
      groupedEntries
        .map((g) => `Group ${g.label}: ${g.entries.length} entries`)
        .join('. '),
    )
  }, [groupedEntries])

  // All hooks above. Conditional returns and event handlers below.
  if (schemaResult.kind === 'error') {
    return (
      <div
        role="alert"
        className="flex flex-1 items-center justify-center text-sm text-destructive"
      >
        <p>Database schema is malformed: {schemaResult.message}</p>
      </div>
    )
  }

  const handleCreate = async () => {
    if (readOnly) return
    if (isCreating) return
    setIsCreating(true)
    try {
      const created = await createEntry(collection.id)
      if (!mountedRef.current) return
      // Announce only AFTER the entry was actually created (Task 9.4 —
      // "RIGHT BEFORE navigate"). A pre-await announcement would
      // mis-announce on failure paths.
      setAnnouncement('Created entry')
      onEntryCreated?.(created)
      navigate(`/page/${created.id}`)
    } catch (err) {
      if (!mountedRef.current) return
      setIsCreating(false)
      toast.error(errorMessage(err, 'Failed to create entry'))
    }
  }

  return (
    <div
        className={
          embedded
            ? 'group/db w-full'
            : 'flex flex-1 flex-col overflow-auto px-4 py-6 md:px-12 md:py-8'
        }
      >
      <div className={embedded ? 'w-full' : "mx-auto flex w-full max-w-[1440px] flex-col"}>
        <div className={embedded ? 'mb-1 flex items-center justify-between gap-3' : 'mb-4 flex flex-wrap items-center justify-between gap-3'}>
          <h1 className={embedded ? 'shrink-0 whitespace-nowrap text-sm font-medium text-foreground' : 'text-2xl font-semibold text-foreground'}>
            {blockTitle(collection, 'Untitled database')}
          </h1>
          <div
            className={
              embedded
                ? 'flex min-w-0 items-center gap-2 overflow-x-auto opacity-0 pointer-coarse:opacity-100 transition-opacity focus-within:opacity-100 group-hover/db:opacity-100 group-focus-within/db:opacity-100'
                : 'flex flex-wrap items-center gap-2'
            }
          >
            {/* `nest-in-pages` — the "open as full page" affordance shares
                this hover-revealed cluster instead of being layered over it
                by the host node, which would draw it on top of the toolbar
                buttons. */}
            {titleAction}
            <DatabaseToolbar
              schema={schema}
              config={viewConfig}
              onConfigChange={userChangeViewConfig}
              viewTabs={viewTabs}
            />
            <PropertyEditor
              collectionId={collection.id}
              existingSchema={schema}
              onPropertyAdded={onCollectionUpdated}
            />
          </div>
        </div>

        <ActiveFilterChips
          filters={viewConfig.filters}
          onRemove={(idx) =>
            userChangeViewConfig({
              ...viewConfig,
              filters: viewConfig.filters.filter((_, i) => i !== idx),
            })
          }
        />

        {loadingEntries && entries.length === 0 ? (
          <GallerySkeleton />
        ) : groupedEntries ? (
          <div
            role="region"
            aria-label={`Gallery of ${entries.length} entries`}
            className="flex flex-col gap-6"
          >
            {groupedEntries.map((bucket) => (
              <section key={bucket.key}>
                <h2 className="mb-2 text-sm font-medium text-muted-foreground">
                  {bucket.label}{' '}
                  <span className="text-xs text-muted-foreground/70">
                    ({bucket.entries.length})
                  </span>
                </h2>
                <ul
                  role="list"
                  aria-label={`Gallery group ${bucket.label}: ${bucket.entries.length} entries`}
                  className="grid gap-4 [grid-template-columns:repeat(auto-fill,minmax(220px,1fr))]"
                >
                  {bucket.entries.map((entry) => (
                    <GalleryCard key={entry.id} entry={entry} schema={schema} actions={entryActions} />
                  ))}
                </ul>
              </section>
            ))}
            <NewEntryCardWrapper
              isCreating={isCreating}
              onCreate={handleCreate}
              standaloneRow
            />
          </div>
        ) : (
          <>
            {entries.length === 0 && !loadingEntries && (
              <p role="status" className="mb-2 text-sm text-muted-foreground">
                No entries yet — create your first one
              </p>
            )}
            <ul
              role="list"
              aria-label={`Gallery of ${entries.length} entries`}
              className="grid gap-4 [grid-template-columns:repeat(auto-fill,minmax(220px,1fr))]"
            >
              {entries.map((entry) => (
                <GalleryCard key={entry.id} entry={entry} schema={schema} actions={entryActions} />
              ))}
              <NewEntryCard isCreating={isCreating} onCreate={handleCreate} />
            </ul>
          </>
        )}

        <div role="status" aria-live="polite" className="sr-only">
          {announcement}
        </div>

        {entriesError && (
          <div
            role="alert"
            className="mt-3 flex items-center justify-between gap-3 rounded border border-destructive/40 bg-destructive/10 px-3 py-2 text-xs text-destructive"
          >
            <span>{entriesError}</span>
            <button
              type="button"
              onClick={() => {
                setEntriesError(null)
                void refetchEntries()
              }}
              className="rounded-md border border-destructive/40 px-2 py-1 text-xs text-destructive hover:bg-destructive/20 focus:outline-none focus:ring-2 focus:ring-ring"
            >
              Retry
            </button>
          </div>
        )}
      </div>
    </div>
  )
}

interface NewEntryCardProps {
  isCreating: boolean
  onCreate: () => void
}

/** The "+ New" button itself, no list-item wrapper. Used both inside
 *  a `<li>` (flat ungrouped layout) and inside a plain `<div>` grid
 *  (grouped layout's standalone row). */
function NewEntryButton({ isCreating, onCreate }: NewEntryCardProps) {
  return (
    <button
      type="button"
      onClick={onCreate}
      disabled={isCreating}
      aria-busy={isCreating}
      aria-label="Create new entry"
      className="flex aspect-[4/3] w-full flex-col items-center justify-center gap-2 rounded-lg border border-dashed border-border bg-background text-sm text-muted-foreground transition-colors duration-150 hover:border-foreground/40 hover:text-foreground focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring disabled:cursor-not-allowed disabled:opacity-60"
    >
      {isCreating ? (
        <Skeleton className="h-6 w-6 rounded-full" />
      ) : (
        <Plus className="h-6 w-6" aria-hidden />
      )}
      <span>{isCreating ? 'Creating…' : 'New entry'}</span>
    </button>
  )
}

/** "+ New" rendered as a `<li>` for use inside the flat `<ul>` grid
 *  in ungrouped layout. */
function NewEntryCard({ isCreating, onCreate }: NewEntryCardProps) {
  return (
    <li role="listitem" className="list-none">
      <NewEntryButton isCreating={isCreating} onCreate={onCreate} />
    </li>
  )
}

interface NewEntryCardWrapperProps extends NewEntryCardProps {
  standaloneRow: boolean
}

/**
 * Renders a single "+ New" card outside the per-group grids in the
 * grouped layout. Wraps it in its own grid so the card width matches
 * the per-group card width visually.
 *
 * The wrapper uses a plain `<div>` (not a `<ul role>`) because the
 * inner button already carries `aria-label="Create new entry"`;
 * surrounding it with a labelled list makes SR users hear "Create
 * new entry, list, 1 item, button Create new entry". The button
 * also drops the `<li>` wrapper to avoid an orphan list-item outside
 * any list.
 */
function NewEntryCardWrapper({ isCreating, onCreate, standaloneRow }: NewEntryCardWrapperProps) {
  if (!standaloneRow) {
    return <NewEntryCard isCreating={isCreating} onCreate={onCreate} />
  }
  return (
    <div className="grid gap-4 [grid-template-columns:repeat(auto-fill,minmax(220px,1fr))]">
      <NewEntryButton isCreating={isCreating} onCreate={onCreate} />
    </div>
  )
}

function GallerySkeleton() {
  return (
    <div
      role="status"
      aria-busy="true"
      aria-label="Loading gallery entries"
      className="grid gap-4 [grid-template-columns:repeat(auto-fill,minmax(220px,1fr))]"
    >
      {Array.from({ length: 8 }).map((_, i) => (
        <div
          key={`skeleton-${i}`}
          className="flex flex-col overflow-hidden rounded-lg border border-border bg-background"
        >
          <Skeleton className="aspect-video w-full rounded-none" />
          <div className="flex flex-col gap-2 p-3">
            <Skeleton className="h-4 w-3/4" />
            <Skeleton className="h-3 w-1/2" />
          </div>
        </div>
      ))}
    </div>
  )
}
