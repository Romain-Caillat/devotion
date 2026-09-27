import type { ReactNode } from 'react'
import { useCallback, useEffect, useMemo, useRef, useState } from 'react'
import { toast } from 'sonner'
import {
  DndContext,
  DragOverlay,
  type DragEndEvent,
  type DragStartEvent,
} from '@dnd-kit/core'
import { sortableKeyboardCoordinates } from '@dnd-kit/sortable'
import { useDragSensors } from '@/hooks/use-drag-sensors'
import { useIsMobile } from '@/hooks/use-is-mobile'
import { LayoutPanelTop } from 'lucide-react'
import {
  createEntry,
  listFilteredCollectionEntries,
  updateEntryValues,
  updatePropertyOptions,
  updateViewConfig,
} from '@/lib/api'
import { useBlockChangeSubscription } from '@/lib/useBlockChangeSubscription'
import { useDebouncedEffect } from '@/lib/useDebouncedEffect'
import {
  parseViewConfig,
  type Block,
  type EntryValues,
  type Property,
  type SelectOption,
  type ViewConfig,
} from '@/lib/types'
import { blockTitle, errorMessage } from '@/lib/utils'
import { editedOptions } from './kanbanOptions'
import { parseSchema, rollupSourceIds } from './schema'
import { DatabaseToolbar } from './DatabaseToolbar'
import { ActiveFilterChips } from './ActiveFilterChips'
import { KanbanColumn } from './KanbanColumn'
import { KanbanCard } from './KanbanCard'
import { useEntryActions } from './useEntryActions'
import { KanbanColumnPicker } from './KanbanColumnPicker'
import { KanbanColumnTabs } from './KanbanColumnTabs'
import { InlineNewCard } from './InlineNewCard'
import { PropertyEditor } from './PropertyEditor'

interface KanbanViewProps {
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

// Tagged variant for the inline-new-card slot. Replaces the previous
// `'__no_value__'` magic string sentinel that could collide with a
// user-named option (review M17). Symbol-equivalent uniqueness is
// guaranteed at the type level via the `kind` discriminator.
type InlineNewSlot =
  | { kind: 'option'; optionId: string; columnValue: string }
  | { kind: 'no_value' }
  | null

/**
 * Story 2.5 — Kanban view. Same data flow as TableView (default view,
 * filtered entries, debounced PATCH); different rendering (cards in
 * columns + drag-and-drop).
 *
 * Group axis selection:
 *   - `viewConfig.groupBy` set + matches a Select property → use it.
 *   - groupBy null + exactly one Select property → implicit auto-pick.
 *   - groupBy null + zero Select properties → empty state (AC9).
 *   - groupBy null + multiple Select properties → ColumnPicker (AC10).
 */
export function KanbanView({
  collection,
  viewBlock,
  onCollectionUpdated,
  viewTabs,
  onViewBlockChanged,
  onEntryCreated,
  readOnly = false,
  embedded = false,
  titleAction,
}: KanbanViewProps) {
  const schemaResult = useMemo(
    () => parseSchema(collection.properties),
    [collection.properties],
  )
  // compute-columns — refetch when a database our rollups read changes.
  const rollupSources = useMemo(
    () => (schemaResult.kind === 'ok' ? rollupSourceIds(schemaResult.value) : new Set<string>()),
    [schemaResult],
  )

  // Story 2.9 — viewBlock is now a parent-owned prop. Seed local
  // viewConfig from it; re-seed on prop change unless localDirty.
  const [viewConfig, setViewConfig] = useState<ViewConfig>(() => {
    const parsed = parseViewConfig(viewBlock.properties)
    return { ...parsed, viewType: 'kanban' }
  })

  const [entries, setEntries] = useState<Block[]>([])
  const [loadingEntries, setLoadingEntries] = useState(true)
  const [entriesError, setEntriesError] = useState<string | null>(null)

  const [inlineNewSlot, setInlineNewSlot] = useState<InlineNewSlot>(null)
  const [inlineNewError, setInlineNewError] = useState<string | null>(null)

  const localDirty = useRef(false)
  // Per-drag snapshot keyed by entryId. Concurrent drags (rare under
  // pointer, possible under keyboard sensor + screen reader) each
  // capture their own pre-drag entries snapshot for clean rollback —
  // the previous single ref would lose the second drag's snapshot
  // when the first failure hit (review M12).
  const preDragSnapshots = useRef<Map<string, Block[]>>(new Map())
  const activeDragRef = useRef<string | null>(null)
  // Mounted backstop — `setEntries` after `createEntry` resolves
  // would warn if the parent unmounted between request and response
  // (review M15).
  const mountedRef = useRef(true)
  useEffect(() => {
    mountedRef.current = true
    return () => {
      mountedRef.current = false
    }
  }, [])

  // Live-region announcement for keyboard / pointer drag (AC11). Plain
  // string state so React rerenders the SR-only div on every change.
  const [announcement, setAnnouncement] = useState('')
  // Currently-dragged entry id for DragOverlay rendering.
  const [activeDrag, setActiveDrag] = useState<string | null>(null)

  /** Entry point for user-initiated config edits (toolbar popovers,
   *  chip removal). Marks the config as dirty so the debounced PATCH
   *  can fire. */
  const userChangeViewConfig = useCallback((next: ViewConfig) => {
    localDirty.current = true
    setViewConfig(next)
  }, [])

  // Story 2.9 — sync local viewConfig buffer when the parent pushes a
  // fresh viewBlock (cross-tab realtime updates). Skip when localDirty
  // so an in-flight user edit isn't silently overwritten.
  useEffect(() => {
    if (localDirty.current) return
    const parsed = parseViewConfig(viewBlock.properties)
    setViewConfig({ ...parsed, viewType: 'kanban' })
  }, [viewBlock])

  // Bug D guard — newest refetch wins, stale responses ignored.
  const refetchSeq = useRef(0)

  // --- Fetch entries ---
  const refetchEntries = useCallback(async () => {
    const seq = ++refetchSeq.current
    try {
      const list = await listFilteredCollectionEntries(collection.id, viewConfig)
      if (!mountedRef.current) return
      if (seq !== refetchSeq.current) return
      setEntries(list)
      setEntriesError(null)
    } catch (err) {
      if (!mountedRef.current) return
      if (seq !== refetchSeq.current) return
      setEntriesError(errorMessage(err, 'Failed to load entries'))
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

  // Story 2.9 — debounce GET fetches at 200ms (collapse keystrokes
  // into one round-trip). Replaces the previous synchronous useEffect.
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
        // Story 2.9 — filter at the client edge.
        if (
          event.collectionId &&
          event.collectionId !== collection.id &&
          !rollupSources.has(event.collectionId)
        )
          return
        if (event.blockType === 'page') {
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

  // --- Drag sensors ---
  // Mouse: drag after 5px. Finger: long-press a card, so swiping across
  // the board scrolls it instead of moving the card under the thumb.
  const sensors = useDragSensors({ keyboard: sortableKeyboardCoordinates })

  const isMobile = useIsMobile()
  const boardRef = useRef<HTMLDivElement>(null)
  const [activeColumn, setActiveColumn] = useState(0)

  // Derive the group property — resolved BEFORE the schema-error early
  // return so the rules-of-hooks invariant holds across renders.
  const groupProperty: Property | null = useMemo(() => {
    if (schemaResult.kind !== 'ok') return null
    const schema = schemaResult.value
    const selectProperties = schema.filter((p) => p.type === 'select')
    if (viewConfig.groupBy) {
      const found = schema.find(
        (p) => p.name.toLowerCase() === viewConfig.groupBy!.toLowerCase() && p.type === 'select',
      )
      if (found) return found
    }
    if (selectProperties.length === 1) return selectProperties[0]
    return null
  }, [schemaResult, viewConfig.groupBy])

  // Group entries into columns. Entries whose group cell is empty go
  // to a synthetic "(no value)" column; entries whose value doesn't
  // match any declared option go to per-value "(orphan: X)" columns.
  // Hoisted above the schema-error early return for hook stability.
  const groups = useMemo(() => {
    if (!groupProperty) return null
    const options = groupProperty.options ?? []
    const byOption = new Map<string, Block[]>()
    const byOrphan = new Map<string, Block[]>()
    const noValue: Block[] = []
    for (const opt of options) byOption.set(opt.id, [])
    for (const entry of entries) {
      const raw = readEntryValue(entry, groupProperty.name)
      if (typeof raw !== 'string' || !raw) {
        noValue.push(entry)
        continue
      }
      const match = options.find((o) => o.name.toLowerCase() === raw.toLowerCase())
      if (match) {
        byOption.get(match.id)!.push(entry)
      } else {
        const bucket = byOrphan.get(raw) ?? []
        bucket.push(entry)
        byOrphan.set(raw, bucket)
      }
    }
    return { options, byOption, byOrphan, noValue }
  }, [entries, groupProperty])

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
  const selectProperties = schema.filter((p) => p.type === 'select')

  const handleDragStart = (event: DragStartEvent) => {
    const id = String(event.active.id)
    activeDragRef.current = id
    setActiveDrag(id)
    if (groupProperty) {
      const entry = entries.find((e) => e.id === id)
      const title = entry ? blockTitle(entry, 'Untitled') : 'card'
      const fromValue = entry ? readEntryValue(entry, groupProperty.name) : null
      const fromLabel = typeof fromValue === 'string' && fromValue ? fromValue : '(no value)'
      setAnnouncement(`Picked up ${title} in ${fromLabel}`)
    }
  }

  const handleDragCancel = (): void => {
    const id = activeDragRef.current
    if (id) {
      const snapshot = preDragSnapshots.current.get(id)
      if (snapshot) {
        if (mountedRef.current) setEntries(snapshot)
        preDragSnapshots.current.delete(id)
      }
      const entry = entries.find((e) => e.id === id)
      const title = entry ? blockTitle(entry, 'Untitled') : 'card'
      setAnnouncement(`Move cancelled, ${title} returned to its column`)
    }
    activeDragRef.current = null
    setActiveDrag(null)
  }

  const handleDragEnd = (event: DragEndEvent) => {
    if (readOnly) return
    const { active, over } = event
    activeDragRef.current = null
    setActiveDrag(null)
    if (!over) return
    const entryId = String(active.id)
    const columnData = over.data.current as { columnValue: string | null; orphan?: boolean } | undefined
    if (!columnData || columnData.orphan) return
    if (!groupProperty) return

    const targetValue = columnData.columnValue
    const entry = entries.find((e) => e.id === entryId)
    if (!entry) return
    const currentValueRaw = readEntryValue(entry, groupProperty.name)
    // Treat undefined / null / "" as "no value" — dropping a no-value
    // card on the no-value column should be a no-op, not an UPDATE
    // writing null over null (review M14).
    const currentValue =
      typeof currentValueRaw === 'string' && currentValueRaw ? currentValueRaw : null
    if (currentValue === targetValue) return
    if (
      typeof currentValue === 'string' &&
      typeof targetValue === 'string' &&
      currentValue.toLowerCase() === targetValue.toLowerCase()
    ) {
      return
    }

    // Per-drag snapshot — captured BEFORE the optimistic mutation so a
    // concurrent second drag can rollback independently.
    preDragSnapshots.current.set(entryId, entries)
    refetchSeq.current++
    setEntries((prev) =>
      prev.map((e) =>
        e.id === entryId
          ? {
              ...e,
              properties: {
                ...e.properties,
                values: {
                  ...((e.properties.values as Record<string, unknown>) ?? {}),
                  [groupProperty.name]: targetValue,
                },
              },
            }
          : e,
      ),
    )
    const targetLabel = typeof targetValue === 'string' && targetValue ? targetValue : '(no value)'
    setAnnouncement(`Moved ${blockTitle(entry, 'Untitled')} to ${targetLabel}`)

    updateEntryValues(entryId, {
      [groupProperty.name]: targetValue,
    } satisfies EntryValues)
      .then((updated) => {
        if (!mountedRef.current) return
        refetchSeq.current++
        setEntries((prev) => prev.map((e) => (e.id === entryId ? updated : e)))
        preDragSnapshots.current.delete(entryId)
      })
      .catch((err) => {
        const snapshot = preDragSnapshots.current.get(entryId)
        if (snapshot) {
          if (mountedRef.current) setEntries(snapshot)
          preDragSnapshots.current.delete(entryId)
        }
        toast.error(errorMessage(err, 'Failed to move card'))
      })
  }

  const handleInlineCommit = async (slot: InlineNewSlot, title: string) => {
    if (readOnly) return
    if (!slot) return
    refetchSeq.current++
    try {
      setInlineNewError(null)
      const created = await createEntry(collection.id, {
        title,
        values:
          slot.kind === 'option' && groupProperty != null
            ? { [groupProperty.name]: slot.columnValue }
            : undefined,
      })
      if (!mountedRef.current) return
      refetchSeq.current++
      setEntries((prev) => [...prev, created])
      setInlineNewSlot(null)
      onEntryCreated?.(created)
    } catch (err) {
      if (!mountedRef.current) return
      setInlineNewError(errorMessage(err, 'Failed to create entry'))
    }
  }

  const activeEntry = activeDrag ? entries.find((e) => e.id === activeDrag) ?? null : null

  // Board columns in display order: one per option, then "(no value)"
  // and the orphan values. Shared by the board and the phone tabs.
  interface BoardColumn {
    key: string
    option: SelectOption | null
    label: string
    entries: Block[]
    orphan?: boolean
    slotOpen: boolean
    onAddEntry: () => void
  }
  const columns: BoardColumn[] = []
  if (groups) {
    for (const option of groups.options) {
      columns.push({
        key: option.id,
        option,
        label: option.name,
        entries: groups.byOption.get(option.id) ?? [],
        slotOpen: inlineNewSlot?.kind === 'option' && inlineNewSlot.optionId === option.id,
        onAddEntry: () => {
          setInlineNewSlot({ kind: 'option', optionId: option.id, columnValue: option.name })
          setInlineNewError(null)
        },
      })
    }
    // The "(no value)" column is only meaningful when at least one
    // entry lacks a value, OR when the user is creating a new card in
    // it (so we don't yank the column out from under them). Otherwise
    // hide it to declutter (audit MEDIUM-14).
    if (groups.noValue.length > 0 || inlineNewSlot?.kind === 'no_value') {
      columns.push({
        key: 'no-value',
        option: null,
        label: '(no value)',
        entries: groups.noValue,
        slotOpen: inlineNewSlot?.kind === 'no_value',
        onAddEntry: () => {
          setInlineNewSlot({ kind: 'no_value' })
          setInlineNewError(null)
        },
      })
    }
    for (const [value, es] of groups.byOrphan.entries()) {
      columns.push({
        key: `orphan-${value}`,
        option: null,
        label: `(orphan: ${value})`,
        entries: es,
        orphan: true,
        slotOpen: false,
        onAddEntry: () => {},
      })
    }
  }

  // `platform/adapt-mobile-layout` — phone board: which column is
  // snapped into view, and jumping to one from its tab.
  const columnElements = (): HTMLElement[] =>
    Array.from(boardRef.current?.querySelectorAll<HTMLElement>('[data-kanban-column]') ?? [])
  const handleBoardScroll = () => {
    const board = boardRef.current
    const cols = columnElements()
    if (!board || cols.length === 0) return
    const origin = cols[0].offsetLeft
    let best = 0
    let bestDistance = Infinity
    cols.forEach((col, i) => {
      const distance = Math.abs(col.offsetLeft - origin - board.scrollLeft)
      if (distance < bestDistance) {
        best = i
        bestDistance = distance
      }
    })
    if (best !== activeColumn) setActiveColumn(best)
  }
  const scrollToColumn = (index: number) => {
    setActiveColumn(index)
    // jsdom has no `scrollIntoView`.
    columnElements()[index]?.scrollIntoView?.({
      behavior: 'smooth',
      block: 'nearest',
      inline: 'start',
    })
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

        {selectProperties.length === 0 ? (
          <KanbanEmptyState
            collection={collection}
            onPropertyAdded={onCollectionUpdated}
            schema={schema}
          />
        ) : !groupProperty ? (
          <KanbanColumnPicker
            selectProperties={selectProperties}
            onPick={(name) => userChangeViewConfig({ ...viewConfig, groupBy: name })}
          />
        ) : (
          <DndContext
            sensors={sensors}
            onDragStart={handleDragStart}
            onDragEnd={handleDragEnd}
            onDragCancel={handleDragCancel}
          >
            <section role="region" aria-label="Kanban board">
              {isMobile && (
                <KanbanColumnTabs
                  columns={columns.map((c) => ({
                    option: c.option,
                    label: c.label,
                    count: c.entries.length,
                    orphan: c.orphan,
                  }))}
                  activeIndex={Math.min(activeColumn, columns.length - 1)}
                  onPick={scrollToColumn}
                />
              )}
              <div
                ref={boardRef}
                onScroll={isMobile ? handleBoardScroll : undefined}
                className={`flex gap-3 overflow-x-auto pb-2 ${
                  // Mandatory snapping fights dnd-kit's auto-scroll while a
                  // card is held, so it is lifted for the length of a drag.
                  isMobile && !activeDrag ? 'snap-x snap-mandatory' : ''
                }`}
              >
                {columns.map((column) => (
                  <KanbanColumn
                    key={column.key}
                    option={column.option}
                    label={column.label}
                    entries={column.entries}
                    schema={schema}
                    groupProperty={groupProperty}
                    onAddEntry={column.onAddEntry}
                    orphan={column.orphan}
                    isInlineNewOpen={column.slotOpen}
                    inlineNewSlot={
                      column.slotOpen ? (
                        <InlineNewCard
                          onCommit={(title) => handleInlineCommit(inlineNewSlot, title)}
                          onCancel={() => setInlineNewSlot(null)}
                          error={inlineNewError}
                        />
                      ) : null
                    }
                    mobile={isMobile}
                    entryActions={entryActions}
                    onEditOption={
                      readOnly || !column.option
                        ? undefined
                        : (next) => {
                            const target = column.option!
                            updatePropertyOptions(
                              collection.id,
                              groupProperty.name,
                              editedOptions(groupProperty.options ?? [], target.id, next),
                            )
                              .then(onCollectionUpdated)
                              .catch((err) =>
                                toast.error(errorMessage(err, 'Could not update the column')),
                              )
                          }
                    }
                  />
                ))}
              </div>
              {/* AC11 — single SR-only live region announces drag-pickup,
               *  drop, and cancel without disturbing visual layout. */}
              <div role="status" aria-live="polite" className="sr-only">
                {announcement}
              </div>
            </section>
            <DragOverlay>
              {activeEntry && groupProperty ? (
                <KanbanCard
                  entry={activeEntry}
                  schema={schema}
                  groupProperty={groupProperty}
                />
              ) : null}
            </DragOverlay>
          </DndContext>
        )}

        {loadingEntries && entries.length === 0 && (
          <p className="mt-3 text-xs text-muted-foreground">Loading entries…</p>
        )}
        {entriesError && (
          <p className="mt-3 text-xs text-destructive" role="alert">
            {entriesError}
          </p>
        )}
      </div>
    </div>
  )
}

function readEntryValue(entry: Block, propertyName: string): unknown {
  const values = entry.properties.values
  if (typeof values !== 'object' || values === null) return undefined
  return (values as Record<string, unknown>)[propertyName]
}

interface KanbanEmptyStateProps {
  collection: Block
  schema: Property[]
  onPropertyAdded: (updated: Block) => void
}

function KanbanEmptyState({
  collection,
  schema,
  onPropertyAdded,
}: KanbanEmptyStateProps) {
  return (
    <div className="mt-4 flex flex-col items-center justify-center gap-3 rounded border border-dashed border-border px-6 py-10 text-center">
      <LayoutPanelTop size={32} aria-hidden className="text-muted-foreground" />
      <div>
        <p className="text-sm font-medium text-foreground">
          Kanban needs a Select column — Add one?
        </p>
        <p className="mt-1 text-xs text-muted-foreground">
          Kanban boards group entries into columns by a Select property.
        </p>
      </div>
      <PropertyEditor
        collectionId={collection.id}
        existingSchema={schema}
        onPropertyAdded={onPropertyAdded}
      />
    </div>
  )
}
