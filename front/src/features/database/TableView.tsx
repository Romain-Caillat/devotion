import { Fragment, useCallback, useEffect, useMemo, useRef, useState } from 'react'
import { toast } from 'sonner'
import { ChevronDown, ChevronRight } from 'lucide-react'
import {
  ApiError,
  createEntry,
  listFilteredCollectionEntries,
  updateEntryValues,
  updateViewConfig,
} from '@/lib/api'
import { useBlockChangeSubscription } from '@/lib/useBlockChangeSubscription'
import { useDebouncedEffect } from '@/lib/useDebouncedEffect'
import {
  parseViewConfig,
  type Block,
  type EntryValues,
  type Property,
  type ViewConfig,
  type ViewType,
} from '@/lib/types'
import { blockTitle, errorMessage } from '@/lib/utils'
import { PropertyEditor } from './PropertyEditor'
import { CellRenderer } from './cells'
import { DatabaseToolbar } from './DatabaseToolbar'
import { ActiveFilterChips } from './ActiveFilterChips'
import { InlineNewRow } from './InlineNewRow'
import { TitleCell } from './TitleCell'
import { parseSchema } from './schema'

interface TableViewProps {
  collection: Block
  /** Story 2.9: the resolved `collection-view` block for this viewType.
   *  Owned by the parent DatabaseView (one block per viewType, cached
   *  per-mount). The child seeds its `viewConfig` from this prop and
   *  bubbles PATCH-success blocks back up via `onViewBlockChanged`. */
  viewBlock: Block
  onCollectionUpdated: (block: Block) => void
  /** Story 2.5: notifies the parent DatabaseView immediately when the
   *  user toggles the view type via the toolbar, so the dispatch flips
   *  before the debounced PATCH + subscription roundtrip lands. */
  onViewTypeChange?: (next: ViewType) => void
  /** Story 2.9: bubble the latest view block to the parent so its
   *  per-viewType cache stays coherent. Without this, a tab flip away
   *  and back would silently restore the pre-edit config from cache. */
  onViewBlockChanged?: (updated: Block) => void
  /** Pushes a freshly-created entry into App.tsx's global `pages`
   *  state so Breadcrumbs / sidebar reflect the new block before the
   *  realtime subscription catches up. */
  onEntryCreated?: (entry: Block) => void
}

/**
 * Table view — Story 2.4 adds Filter / Sort / Group on top of
 * Story 2.3's inline entry creation.
 *
 * Load order (AC5 — no flash of unfiltered content):
 *   1. Fetch the default `collection-view` (lazy-created by the backend).
 *   2. Parse the view's persisted ViewConfig.
 *   3. Fetch the filtered entry list using that config.
 *   4. Render.
 *
 * Persistence: view-config edits PATCH the view block debounced at
 * 400ms (AC2). Cross-tab updates arrive via the `blockChanged`
 * subscription on the view block id (AC6).
 */
export function TableView({
  collection,
  viewBlock,
  onCollectionUpdated,
  onViewTypeChange,
  onViewBlockChanged,
  onEntryCreated,
}: TableViewProps) {
  const schemaResult = useMemo(
    () => parseSchema(collection.properties),
    [collection.properties],
  )

  // Story 2.9 — `viewBlock` is now a required prop owned by the
  // parent DatabaseView. Initial seed and prop-change re-seed both
  // happen via the useEffect below; the local `setViewConfig` state
  // is the user's in-flight edit buffer.
  const [viewConfig, setViewConfig] = useState<ViewConfig>(() => {
    const parsed = parseViewConfig(viewBlock.properties)
    return { ...parsed, viewType: 'table' }
  })

  const [entries, setEntries] = useState<Block[]>([])
  const [loadingEntries, setLoadingEntries] = useState(true)
  const [entriesError, setEntriesError] = useState<string | null>(null)
  const [inlineRowOpen, setInlineRowOpen] = useState(false)
  const [inlineRowError, setInlineRowError] = useState<string | null>(null)
  const [inlineRowKey, setInlineRowKey] = useState(0)
  const [collapsedGroups, setCollapsedGroups] = useState<Set<string>>(new Set())

  // --- Concurrency (Story 2.4 review 2c "dirty-flag") ---
  // Distinguishes "user typed this" from "server / subscription pushed
  // this". The debounced PATCH fires only when localDirty is true (so
  // initial load + subscription sync are silent); the subscription
  // handler skips the remote-config refetch while localDirty is true
  // (so our in-flight edit isn't overwritten by an async `blockChanged`
  // event that arrived after the user started typing). Cleared on a
  // successful PATCH.
  const localDirty = useRef(false)

  // Pending orphan-removal timer — `setTimeout` handle that persists
  // the cleaned config after the 5 s undo toast auto-dismisses. `null`
  // means no orphan recovery is in flight; Undo cancels it.
  const orphanDismissTimer = useRef<ReturnType<typeof setTimeout> | null>(null)
  const cancelPendingOrphanPersist = useCallback(() => {
    if (orphanDismissTimer.current != null) {
      clearTimeout(orphanDismissTimer.current)
      orphanDismissTimer.current = null
    }
  }, [])

  /** Entry point for user-initiated config edits (toolbar popovers,
   *  chip removal). Marks the config as dirty so the debounced PATCH
   *  can fire. Also notifies the parent DatabaseView when the user
   *  flipped the view type so the dispatch can swap immediately
   *  rather than wait for the debounced PATCH + subscription cycle. */
  const prevViewTypeRef = useRef<ViewConfig['viewType']>('table')
  const userChangeViewConfig = useCallback(
    (next: ViewConfig) => {
      localDirty.current = true
      // Notify parent OUTSIDE the setState updater — calling a parent
      // setter from inside the updater triggers React's "Cannot update
      // a component while rendering a different component" warning AND
      // silently drops the parent state update under StrictMode.
      if (next.viewType !== prevViewTypeRef.current) {
        prevViewTypeRef.current = next.viewType
        onViewTypeChange?.(next.viewType)
      }
      setViewConfig(next)
    },
    [onViewTypeChange],
  )

  // Story 2.9 — sync the local `viewConfig` buffer when the parent
  // pushes a fresh `viewBlock` prop (initial mount + cross-tab realtime
  // updates). Skip when the user has an in-flight edit (`localDirty`)
  // so a slow-arriving subscription event doesn't clobber what the
  // user just typed. Force viewType to 'table' (the parent's dispatch
  // decision wins over the persisted value during the brief window
  // where the activeViewType PATCH is in flight).
  useEffect(() => {
    if (localDirty.current) return
    const parsed = parseViewConfig(viewBlock.properties)
    setViewConfig({ ...parsed, viewType: 'table' })
  }, [viewBlock])

  // Bug D guard — concurrent in-flight refetches: the latest call's
  // sequence wins. Without this, a slow refetch from a prior subscription
  // event resolves AFTER an optimistic create + faster refetch, and
  // setEntries(staleList) erases entries the user just created.
  const refetchSeq = useRef(0)

  // --- Fetch entries with the current view config ---
  const refetchEntries = useCallback(async () => {
    const seq = ++refetchSeq.current
    try {
      const list = await listFilteredCollectionEntries(collection.id, viewConfig)
      // Stale response — a newer refetch / mutation already won.
      if (seq !== refetchSeq.current) return
      setEntries(list)
      setEntriesError(null)
    } catch (err) {
      if (seq !== refetchSeq.current) return
      // AC7 orphan recovery (Story 2.4, decision 1a — spec-literal):
      // drop every stale filter / sort / groupBy reference locally,
      // show a 5s Undo toast, persist ONLY on dismiss, NOT on Undo.
      const orphanNames = extractOrphanPropertyNames(err)
      if (orphanNames.length > 0) {
        applyOrphanRecovery(orphanNames)
        return
      }
      setEntriesError(errorMessage(err, 'Failed to load entries'))
    } finally {
      if (seq === refetchSeq.current) setLoadingEntries(false)
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [collection.id, viewConfig])

  // Story 2.9 — debounce GET fetches at 200 ms so a flurry of viewConfig
  // edits (typing into a Filter) collapses into one round-trip.
  useDebouncedEffect(
    () => {
      void refetchEntries()
    },
    [refetchEntries],
    200,
  )

  // Realtime: any page-typed change refetches the entry list. The
  // view-block change branch is gone — Story 2.9's parent DatabaseView
  // owns the per-viewType view block fetch and pushes a fresh prop
  // down (which the prop-sync useEffect above re-seeds).
  useBlockChangeSubscription(
    useCallback(
      (event) => {
        // Story 2.9 — filter at the client edge. Closes the N×M
        // fan-out where every page write in any database refetched
        // every open view in every other database.
        if (event.collectionId && event.collectionId !== collection.id) return
        if (event.blockType === 'page') {
          void refetchEntries()
        }
      },
      [collection.id, refetchEntries],
    ),
  )

  // Reset collapsed-group state when the group-by property changes.
  // Labels are per-dimension; carrying them across dimensions would
  // re-apply a collapse to a coincidentally-named group on the new
  // axis, which is never the user's intent.
  useEffect(() => {
    setCollapsedGroups(new Set())
  }, [viewConfig.groupBy])

  // --- Debounced persistence of view-config edits ---
  // Only fires when the user has edited locally (localDirty). Initial
  // load and subscription-driven sync both leave localDirty false.
  useDebouncedEffect(
    () => {
      if (!localDirty.current) return
      updateViewConfig(viewBlock.id, viewConfig)
        .then((updated) => {
          // Story 2.9 — bubble the latest block to the parent so its
          // per-viewType cache stays coherent (otherwise a tab flip
          // away and back would silently restore the pre-edit config).
          onViewBlockChanged?.(updated)
          localDirty.current = false
        })
        .catch((err) => {
          // Stable id deduplicates repeat errors during debounced
          // edits — without it, every keystroke that re-PATCHes an
          // invalid filter stacks a fresh toast and the visible one
          // never auto-dismisses (audit 2026-04-25 HIGH-6).
          toast.error(errorMessage(err, 'Failed to save view config'), {
            id: 'view-config-error',
          })
        })
    },
    [viewConfig, viewBlock, onViewBlockChanged],
    400,
  )

  /** AC7 spec-literal orphan recovery. Removes every filter/sort
   *  whose property is in `orphanNames`, clears groupBy if it
   *  matches, shows a single 5 s Undo toast. The cleaned config is
   *  persisted only on auto-dismiss; Undo cancels the timer and
   *  re-validates against the current schema before restoring. */
  function applyOrphanRecovery(orphanNames: string[]) {
    const orphans = new Set(orphanNames.map((n) => n.toLowerCase()))
    const snapshot = viewConfig
    const cleaned: ViewConfig = {
      viewType: snapshot.viewType,
      filters: snapshot.filters.filter((f) => !orphans.has(f.property.toLowerCase())),
      sorts: snapshot.sorts.filter((s) => !orphans.has(s.property.toLowerCase())),
      groupBy:
        snapshot.groupBy && orphans.has(snapshot.groupBy.toLowerCase())
          ? null
          : snapshot.groupBy,
    }
    // Local-only update — NO localDirty flag, NO debounced PATCH.
    setViewConfig(cleaned)
    cancelPendingOrphanPersist()
    orphanDismissTimer.current = setTimeout(() => {
      orphanDismissTimer.current = null
      updateViewConfig(viewBlock.id, cleaned)
        .then((updated) => onViewBlockChanged?.(updated))
        .catch((err) =>
          toast.error(errorMessage(err, 'Failed to save view config'), {
            id: 'view-config-error',
          }),
        )
    }, 5000)
    const removedLabel = orphanNames.length === 1 ? orphanNames[0] : `${orphanNames.length} properties`
    toast(
      `Removed stale filter/sort/group referring to '${removedLabel}' (property no longer exists).`,
      {
        duration: 5000,
        action: {
          label: 'Undo',
          onClick: () => {
            cancelPendingOrphanPersist()
            const stillOrphan = orphanNames.some(
              (name) =>
                !schemaNames.has(name.toLowerCase()),
            )
            if (stillOrphan) {
              toast.error(
                `Cannot restore: property '${orphanNames[0]}' is still missing from the schema.`,
              )
              return
            }
            setViewConfig(snapshot)
          },
        },
      },
    )
  }

  // Pre-compute a lowercased set of current schema names for Undo
  // validation (handleCellCommit doesn't need it but Undo does).
  const schemaNames = useMemo(() => {
    const s = new Set<string>()
    if (schemaResult.kind === 'ok') {
      for (const p of schemaResult.value) s.add(p.name.toLowerCase())
    }
    return s
  }, [schemaResult])

  // Group entries by the group-by value when active. Server returns
  // rows already ordered (group key first, then sorts) so a single
  // forward-walk suffices to emit headers.
  // Computed BEFORE the schema-error early return so the hook order
  // stays stable across renders (rules-of-hooks).
  const groups = useMemo(() => {
    if (!viewConfig.groupBy) return null
    const key = viewConfig.groupBy
    const result: { value: string; entries: Block[] }[] = []
    for (const entry of entries) {
      const values = entry.properties.values
      const raw =
        typeof values === 'object' && values !== null
          ? (values as Record<string, unknown>)[key]
          : undefined
      const label = typeof raw === 'string' && raw ? raw : '(no value)'
      const last = result[result.length - 1]
      if (last && last.value === label) {
        last.entries.push(entry)
      } else {
        result.push({ value: label, entries: [entry] })
      }
    }
    return result
  }, [entries, viewConfig.groupBy])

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

  const schema = schemaResult.value

  const handleCellCommit = async (
    entry: Block,
    propertyName: string,
    value: unknown,
  ) => {
    // Invalidate any in-flight refetch BEFORE awaiting so its stale
    // list cannot overwrite our optimistic per-row replace (Bug D).
    refetchSeq.current++
    try {
      const updated = await updateEntryValues(entry.id, {
        [propertyName]: value,
      } satisfies EntryValues)
      refetchSeq.current++
      setEntries((prev) => prev.map((e) => (e.id === entry.id ? updated : e)))
    } catch (err) {
      toast.error(errorMessage(err, 'Failed to update cell'))
    }
  }

  const handleInlineCommit = async (draft: {
    title?: string
    values?: Record<string, unknown>
  }) => {
    refetchSeq.current++
    try {
      setInlineRowError(null)
      const created = await createEntry(collection.id, draft)
      refetchSeq.current++
      setEntries((prev) => [...prev, created])
      setInlineRowKey((k) => k + 1)
      onEntryCreated?.(created)
    } catch (err) {
      setInlineRowError(errorMessage(err, 'Failed to create entry'))
    }
  }

  const toggleGroup = (value: string) => {
    setCollapsedGroups((prev) => {
      const next = new Set(prev)
      if (next.has(value)) next.delete(value)
      else next.add(value)
      return next
    })
  }

  return (
    <div className="flex flex-1 flex-col overflow-auto px-4 py-6 md:px-12 md:py-8">
      <div className="mx-auto w-full max-w-[960px]">
        <div className="mb-4 flex items-center justify-between gap-3">
          <h1 className="text-2xl font-semibold text-foreground">
            {blockTitle(collection, 'Untitled database')}
          </h1>
          <div className="flex items-center gap-2">
            <DatabaseToolbar
              schema={schema}
              config={viewConfig}
              onConfigChange={userChangeViewConfig}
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
        <div className="overflow-x-auto rounded-lg border border-border">
          <table
            className="w-full border-collapse text-sm"
            role="table"
            aria-label="Database table view"
          >
            <thead>
              <tr className="border-b border-border bg-muted/30">
                {schema.map((property: Property) => (
                  <th
                    key={property.name}
                    scope="col"
                    className="p-0 text-left text-xs font-medium text-muted-foreground"
                  >
                    <PropertyEditor
                      collectionId={collection.id}
                      existingSchema={schema}
                      onPropertyAdded={onCollectionUpdated}
                      editingProperty={property}
                    />
                  </th>
                ))}
              </tr>
            </thead>
            <tbody>
              {loadingEntries && entries.length === 0 && (
                <tr>
                  <td
                    colSpan={schema.length}
                    className="px-3 py-2 text-xs text-muted-foreground"
                  >
                    Loading entries…
                  </td>
                </tr>
              )}
              {entriesError && (
                <tr>
                  <td
                    colSpan={schema.length}
                    className="px-3 py-2 text-xs text-destructive"
                  >
                    {entriesError}
                  </td>
                </tr>
              )}
              {groups === null
                ? entries.map((entry) => renderRow(entry, schema, handleCellCommit))
                : groups.map((group, groupIdx) => {
                    const expanded = !collapsedGroups.has(group.value)
                    return (
                      <Fragment key={`group-${groupIdx}`}>
                        <tr
                          role="rowheader"
                          aria-expanded={expanded}
                          className="border-t border-border bg-muted/20"
                        >
                          <th
                            colSpan={schema.length}
                            className="px-3 py-1.5 text-left text-xs font-medium text-foreground"
                          >
                            <button
                              type="button"
                              onClick={() => toggleGroup(group.value)}
                              className="inline-flex items-center gap-1.5 rounded px-1 py-0.5 hover:bg-muted focus:outline-none focus:ring-2 focus:ring-ring"
                              aria-label={`Toggle group ${group.value}`}
                              aria-expanded={expanded}
                            >
                              {expanded ? (
                                <ChevronDown size={14} aria-hidden />
                              ) : (
                                <ChevronRight size={14} aria-hidden />
                              )}
                              <span>{group.value}</span>
                              <span className="text-muted-foreground">
                                · {group.entries.length}
                              </span>
                            </button>
                          </th>
                        </tr>
                        {expanded &&
                          group.entries.map((entry) =>
                            renderRow(entry, schema, handleCellCommit),
                          )}
                      </Fragment>
                    )
                  })}
              {inlineRowOpen ? (
                <InlineNewRow
                  key={inlineRowKey}
                  schema={schema}
                  onCommit={handleInlineCommit}
                  onCancel={() => {
                    setInlineRowOpen(false)
                    setInlineRowError(null)
                  }}
                  error={inlineRowError}
                />
              ) : (
                <tr>
                  <td
                    colSpan={schema.length}
                    className="px-3 py-2 text-left text-xs text-muted-foreground"
                  >
                    <button
                      type="button"
                      className="rounded px-1 py-0.5 hover:bg-muted hover:text-foreground focus:outline-none focus:ring-2 focus:ring-ring"
                      aria-label="Create new entry"
                      onClick={() => {
                        setInlineRowOpen(true)
                        setInlineRowError(null)
                      }}
                    >
                      + New
                    </button>
                  </td>
                </tr>
              )}
            </tbody>
          </table>
        </div>
      </div>
    </div>
  )
}

function renderRow(
  entry: Block,
  schema: Property[],
  onCellCommit: (entry: Block, name: string, value: unknown) => Promise<void>,
) {
  return (
    <tr key={entry.id} className="border-t border-border">
      {schema.map((property, idx) => (
        <td key={property.name} className="p-0 align-middle">
          {idx === 0 ? (
            <TitleCell entry={entry} />
          ) : (
            <CellRenderer
              property={property}
              value={readEntryValue(entry, property.name)}
              onCommit={(v) => void onCellCommit(entry, property.name, v)}
              ariaLabel={`${property.name} for entry ${blockTitle(entry, 'Untitled')}`}
            />
          )}
        </td>
      ))}
    </tr>
  )
}

function readEntryValue(entry: Block, propertyName: string): unknown {
  const values = entry.properties.values
  if (typeof values !== 'object' || values === null) return undefined
  return (values as Record<string, unknown>)[propertyName]
}

/**
 * Extract every orphan-property name referenced by a backend
 * `VALIDATION_ERROR_ORPHAN_PROPERTY`. Prefers the structured error
 * (ApiError.code + ApiError.orphanProperty) and falls back to regex
 * matching across the message so accumulator errors like
 * `"Unknown property 'A' ...; Unknown property 'B' ..."` yield both
 * names in one pass. Non-orphan errors return `[]`.
 */
function extractOrphanPropertyNames(err: unknown): string[] {
  if (!(err instanceof ApiError)) return []
  if (err.code !== 'VALIDATION_ERROR_ORPHAN_PROPERTY') return []
  const names = new Set<string>()
  if (err.orphanProperty) names.add(err.orphanProperty)
  for (const m of err.message.matchAll(/Unknown property '([^']+)'/g)) {
    names.add(m[1])
  }
  return Array.from(names)
}


