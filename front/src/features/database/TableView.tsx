import type { ReactNode } from 'react'
import { Fragment, useCallback, useEffect, useMemo, useRef, useState } from 'react'
import { useVirtualizer } from '@tanstack/react-virtual'
import { toast } from 'sonner'
import { ChevronDown, ChevronRight } from 'lucide-react'
import { useTranslation } from 'react-i18next'
import { useEntryPath } from '@/lib/entryPath'
import { i18n } from '@/i18n'
import {
  ApiError,
  getBlocksByIds,
  listFilteredCollectionEntries,
} from '@/lib/api'
import { useBlockChangeSubscription } from '@/lib/useBlockChangeSubscription'
import { useDebouncedEffect } from '@/lib/useDebouncedEffect'
import {
  parseViewConfig,
  type Block,
  type EntryValues,
  type Property,
  type ViewConfig,
} from '@/lib/types'
import { blockTitle } from '@/lib/utils'
import { keepRefusedCell } from '@/lib/offline/kept'
import { saveEntryValues } from '@/features/offline/writes'
import { databaseErrorText } from './errorText'
import { PropertyEditor } from './PropertyEditor'
import { ColumnHeaderMenu } from './ColumnHeaderMenu'
import { CellRenderer } from './cells'
import { DatabaseHeader } from './DatabaseHeader'
import { useCreateEntryInView, useViewSource } from './viewSource'
import { ActiveFilterChips } from './ActiveFilterChips'
import { InlineNewRow } from './InlineNewRow'
import { EntryCardList } from './EntryCardList'
import { useEntryActions, type EntryActions } from './useEntryActions'
import { useIsMobile } from '@/hooks/use-is-mobile'
import { useNavigate } from 'react-router'
import { TitleCell } from './TitleCell'
import { parseSchema, rollupSourceIds } from './schema'
import { TableFooter } from './TableFooter'
import { forgetProperty } from './viewConfigEdits'
import { cellClearValue } from '@/lib/crypto/protect'

interface TableViewProps {
  collection: Block
  /** Story 2.9: the resolved `collection-view` block for this viewType.
   *  Owned by the parent DatabaseView (one block per viewType, cached
   *  per-mount). The child seeds its `viewConfig` from this prop and
   *  bubbles PATCH-success blocks back up via `onViewBlockChanged`. */
  viewBlock: Block
  onCollectionUpdated: (block: Block) => void
  /** `databases/manage-named-views` — the strip of named views,
   *  owned by `DatabaseView` and rendered at the head of the toolbar. */
  viewTabs?: ReactNode
  /** Story 2.9: bubble the latest view block to the parent so its
   *  per-viewType cache stays coherent. Without this, a tab flip away
   *  and back would silently restore the pre-edit config from cache. */
  onViewBlockChanged?: (updated: Block) => void
  /** Pushes a freshly-created entry into App.tsx's global `pages`
   *  state so Breadcrumbs / sidebar reflect the new block before the
   *  realtime subscription catches up. */
  onEntryCreated?: (entry: Block) => void
  /** Story 4.4 — read-only guest surface: disable cell commit + inline
   *  entry creation. */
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
  viewTabs,
  onViewBlockChanged,
  onEntryCreated,
  readOnly = false,
  embedded = false,
  titleAction,
}: TableViewProps) {
  const { t } = useTranslation(['database', 'common'])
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
  // databases/embed-linked-views — where settings are saved and whether
  // they may be; new entries go through the view (prefill, hidden hint).
  const viewSource = useViewSource()
  const createEntryInView = useCreateEntryInView(collection, viewBlock, viewConfig)

  const [entries, setEntries] = useState<Block[]>([])
  const [loadingEntries, setLoadingEntries] = useState(true)
  const [entriesError, setEntriesError] = useState<string | null>(null)
  const [inlineRowOpen, setInlineRowOpen] = useState(false)
  const [inlineRowError, setInlineRowError] = useState<string | null>(null)
  const [inlineRowKey, setInlineRowKey] = useState(0)
  const [collapsedGroups, setCollapsedGroups] = useState<Set<string>>(new Set())
  // `platform/adapt-mobile-layout` — a phone gets the entries as cards.
  const isMobile = useIsMobile()
  const navigate = useNavigate()
  const entryPath = useEntryPath()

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
   *  can fire. */
  const userChangeViewConfig = useCallback((next: ViewConfig) => {
    localDirty.current = true
    setViewConfig(next)
  }, [])

  // Story 2.9 — sync the local `viewConfig` buffer when the parent
  // pushes a fresh `viewBlock` prop (initial mount + cross-tab realtime
  // updates). Skip when the user has an in-flight edit (`localDirty`)
  // so a slow-arriving subscription event doesn't clobber what the
  // user just typed. Force viewType to 'table': this component only
  // ever renders table views.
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
      setEntriesError(databaseErrorText(err, t('table.loadFailed')))
    } finally {
      if (seq === refetchSeq.current) setLoadingEntries(false)
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [collection.id, viewConfig])

  const entryActions = useEntryActions({
    readOnly,
    setEntries,
    refetchSeqRef: refetchSeq,
    refetchEntries,
  })

  // Story 2.9 — debounce GET fetches at 200 ms so a flurry of viewConfig
  // edits (typing into a Filter) collapses into one round-trip.
  useDebouncedEffect(
    () => {
      void refetchEntries()
    },
    [refetchEntries],
    200,
  )

  // Story 2.10 — Relation chip resolution. Walk every visible row's
  // values, collect each Relation property's UUID into a `Set<string>`,
  // then fetch the lot in one batched `blocksByIds` call. Avoids the
  // N+1 per-cell `block(id)` query that would otherwise fire 100+
  // round-trips on a 100-row table with 2 Relation columns.
  //
  // Hoisted ABOVE any early-return so the hook order stays stable
  // across renders (rules-of-hooks — same pattern as `groups`).
  const visibleRelationTargetIds = useMemo(() => {
    const out = new Set<string>()
    if (schemaResult.kind !== 'ok') return out
    const relationProps = schemaResult.value.filter(
      (p) => p.type === 'relation',
    )
    if (relationProps.length === 0) return out
    for (const entry of entries) {
      const values = entry.properties.values
      if (typeof values !== 'object' || values === null) continue
      for (const p of relationProps) {
        const raw = (values as Record<string, unknown>)[p.name]
        if (typeof raw === 'string' && raw) out.add(raw)
      }
    }
    return out
  }, [entries, schemaResult])

  // Story 2.10 — relation target collection ids, used by the
  // subscription handler to invalidate the chip cache when a write
  // hits a target collection (the cached title may be stale).
  const relationTargetCollectionIds = useMemo(() => {
    const out = new Set<string>()
    if (schemaResult.kind !== 'ok') return out
    for (const p of schemaResult.value) {
      if (p.type === 'relation' && p.targetCollectionId) {
        out.add(p.targetCollectionId)
      }
    }
    return out
  }, [schemaResult])

  // compute-columns — rollups read other databases: their writes change
  // our values, so their events refetch too.
  const rollupSources = useMemo(
    () => (schemaResult.kind === 'ok' ? rollupSourceIds(schemaResult.value) : new Set<string>()),
    [schemaResult],
  )

  // Story 2.10 — virtualization scroll-container ref. Set on a
  // dedicated wrapper around the `<table>` (NOT the outer page scroll)
  // so the virtualizer's scrollMargin calculations stay simple.
  const scrollParentRef = useRef<HTMLDivElement>(null)

  // Map<targetId, Block | null> — Block when alive, `null` when the
  // batched fetch returned nothing (deleted / never existed). Absent
  // ids = fetch in flight (RelationCell renders the transient
  // placeholder).
  const [resolvedRelations, setResolvedRelations] = useState<
    Map<string, Block | null>
  >(new Map())
  const relationFetchSeq = useRef(0)
  // Code-review-followup fix: bump on subscription-driven invalidation
  // so the resolution effect re-runs even when `idsKey` is unchanged.
  // Without this, deleting an id from `resolvedRelations` on a remote
  // write would leave the chip stuck on the transient `…` placeholder
  // because the effect's deps wouldn't change.
  const [invalidationVersion, setInvalidationVersion] = useState(0)
  const idsKey = useMemo(
    () => Array.from(visibleRelationTargetIds).sort().join(','),
    [visibleRelationTargetIds],
  )

  useEffect(() => {
    if (visibleRelationTargetIds.size === 0) {
      setResolvedRelations((prev) => (prev.size === 0 ? prev : new Map()))
      return
    }
    const missing = Array.from(visibleRelationTargetIds).filter(
      (id) => !resolvedRelations.has(id),
    )
    if (missing.length === 0) return
    const seq = ++relationFetchSeq.current
    void getBlocksByIds(missing)
      .then((rows) => {
        if (seq !== relationFetchSeq.current) return
        setResolvedRelations((prev) => {
          const next = new Map(prev)
          const found = new Set(rows.map((r) => r.id))
          for (const id of missing) {
            next.set(id, found.has(id) ? rows.find((r) => r.id === id)! : null)
          }
          return next
        })
      })
      .catch(() => {
        if (seq !== relationFetchSeq.current) return
        setResolvedRelations((prev) => {
          const next = new Map(prev)
          for (const id of missing) next.set(id, null)
          return next
        })
      })
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [idsKey, invalidationVersion])

  // Realtime: any page-typed change refetches the entry list. The
  // view-block change branch is gone — Story 2.9's parent DatabaseView
  // owns the per-viewType view block fetch and pushes a fresh prop
  // down (which the prop-sync useEffect above re-seeds).
  useBlockChangeSubscription(
    useCallback(
      (event) => {
        // Story 2.10 (post-review) — Relation chip cache invalidation
        // covers BOTH cross-collection writes AND self-relation writes
        // in our own collection. Drop only the affected id (not the
        // whole map) so 100 visible Relation chips don't all flicker
        // through "…" placeholder on every unrelated write to a target.
        const eventCollectionMatchesARelationTarget =
          event.collectionId &&
          (relationTargetCollectionIds.has(event.collectionId) ||
            event.collectionId === collection.id)
        if (eventCollectionMatchesARelationTarget && event.id) {
          setResolvedRelations((prev) => {
            if (!prev.has(event.id)) return prev
            const next = new Map(prev)
            next.delete(event.id)
            return next
          })
          // Bump the invalidation version so the resolution effect
          // re-runs and the deleted id is re-fetched (resolves to
          // `null` if soft-deleted, refreshes title if renamed).
          setInvalidationVersion((v) => v + 1)
        }

        // Story 2.9 — filter at the client edge. Closes the N×M
        // fan-out where every page write in any database refetched
        // every open view in every other database.
        if (
          event.collectionId &&
          event.collectionId !== collection.id &&
          !rollupSources.has(event.collectionId)
        ) {
          return
        }
        if (event.blockType === 'page') {
          void refetchEntries()
        }
      },
      [collection.id, refetchEntries, relationTargetCollectionIds, rollupSources],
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
      if (!viewSource.canEditConfig) return
      viewSource.saveConfig(viewBlock, viewConfig)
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
          toast.error(databaseErrorText(err, t('table.saveViewFailed')), {
            id: 'view-config-error',
          })
        })
    },
    [viewConfig, viewBlock, onViewBlockChanged, viewSource],
    400,
    { flushOnUnmount: true },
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
      hiddenProperties: snapshot.hiddenProperties,
      hiddenOptions: snapshot.hiddenOptions,
    }
    // Local-only update — NO localDirty flag, NO debounced PATCH.
    setViewConfig(cleaned)
    cancelPendingOrphanPersist()
    orphanDismissTimer.current = setTimeout(() => {
      orphanDismissTimer.current = null
      if (!viewSource.canEditConfig) return
      viewSource.saveConfig(viewBlock, cleaned)
        .then((updated) => onViewBlockChanged?.(updated))
        .catch((err) =>
          toast.error(databaseErrorText(err, t('table.saveViewFailed')), {
            id: 'view-config-error',
          }),
        )
    }, 5000)
    toast(
      orphanNames.length === 1
        ? t('table.orphanRemoved', { name: orphanNames[0] })
        : t('table.orphanRemovedMany', { count: orphanNames.length }),
      {
        duration: 5000,
        action: {
          label: t('common:actions.undo'),
          onClick: () => {
            cancelPendingOrphanPersist()
            const stillOrphan = orphanNames.some(
              (name) =>
                !schemaNames.has(name.toLowerCase()),
            )
            if (stillOrphan) {
              toast.error(t('table.restoreFailed', { name: orphanNames[0] }))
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
      const raw = cellClearValue(
        typeof values === 'object' && values !== null
          ? (values as Record<string, unknown>)[key]
          : undefined,
      )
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

  // Story 2.10 — TableView row virtualisation (AC5). Gated at
  // `entries.length >= 100` AND `groups === null` — the flat-list path
  // is the realistic large-table case (CRM list, transactions, etc.).
  // The grouped path stays legacy for now: virtualising mixed-kind
  // (header / entry / inline-new) row streams adds non-trivial
  // complexity for a niche case (group-by on 10k entries is rare). A
  // future polish story can extend the VirtualRow flatten.
  const useVirtualization = entries.length >= 100 && groups === null
  const rowVirtualizer = useVirtualizer({
    count: entries.length,
    getScrollElement: () => scrollParentRef.current,
    estimateSize: () => 36,
    overscan: 10,
  })
  const virtualItems = useVirtualization ? rowVirtualizer.getVirtualItems() : []
  const totalSize = useVirtualization ? rowVirtualizer.getTotalSize() : 0
  // Code-review fix: clamp to >= 0. After a state change that shrinks
  // `entries` (refetch removed rows), `getVirtualItems()` can momentarily
  // report a `[last].end` from the previous larger range until the next
  // measure pass; the resulting negative `<td height>` was harmless in
  // browsers (computed as 0) but a transient `paddingTop > totalSize`
  // would cause a one-frame scroll-jump. Math.max(0, …) makes the
  // intermediate state visually stable.
  const paddingTop =
    useVirtualization && virtualItems.length > 0
      ? Math.max(0, virtualItems[0].start)
      : 0
  const paddingBottom =
    useVirtualization && virtualItems.length > 0
      ? Math.max(0, totalSize - virtualItems[virtualItems.length - 1].end)
      : 0

  if (schemaResult.kind === 'error') {
    return (
      <div
        role="alert"
        className="flex flex-1 items-center justify-center text-sm text-destructive"
      >
        <p>{t('table.schemaMalformed', { detail: schemaResult.message })}</p>
      </div>
    )
  }

  const schema = schemaResult.value
  // `databases/manage-named-views` — the columns this view shows. The
  // first column (the entry title) is never hidden.
  const hiddenColumns = new Set(viewConfig.hiddenProperties.map((n) => n.toLowerCase()))
  const columns = schema.filter((p, i) => i === 0 || !hiddenColumns.has(p.name.toLowerCase()))

  const handleCellCommit = async (
    entry: Block,
    propertyName: string,
    value: unknown,
  ) => {
    if (readOnly) return
    // Invalidate any in-flight refetch BEFORE awaiting so its stale
    // list cannot overwrite our optimistic per-row replace (Bug D).
    refetchSeq.current++
    try {
      const updated = await saveEntryValues(
        entry,
        { [propertyName]: value } satisfies EntryValues,
        { collection },
      )
      refetchSeq.current++
      setEntries((prev) => prev.map((e) => (e.id === entry.id ? updated : e)))
    } catch (err) {
      // platform/work-offline — refused for good: the value is kept.
      const kept = keepRefusedCell(err, {
        entryId: entry.id,
        entryTitle: blockTitle(entry, ''),
        column: propertyName,
        value,
      })
      if (!kept) toast.error(databaseErrorText(err, t('table.updateCellFailed')))
    }
  }

  const handleInlineCommit = async (draft: {
    title?: string
    values?: Record<string, unknown>
  }) => {
    refetchSeq.current++
    try {
      setInlineRowError(null)
      const created = await createEntryInView(draft)
      refetchSeq.current++
      setEntries((prev) => [...prev, created])
      setInlineRowKey((k) => k + 1)
      onEntryCreated?.(created)
    } catch (err) {
      setInlineRowError(databaseErrorText(err, t('table.createEntryFailed')))
    }
  }

  // Phone: no inline row with a cell per property — create an untitled
  // entry and open its page, where each property is edited full-width.
  const handleMobileCreate = async () => {
    refetchSeq.current++
    try {
      const created = await createEntryInView()
      refetchSeq.current++
      setEntries((prev) => [...prev, created])
      onEntryCreated?.(created)
      navigate(entryPath(created.id))
    } catch (err) {
      toast.error(databaseErrorText(err, t('table.createEntryFailed')))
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
    <div
      className={
        embedded
          ? 'group/db w-full'
          : 'flex flex-1 flex-col overflow-auto px-4 py-6 md:px-12 md:py-8'
      }
    >
      <div className={embedded ? 'w-full' : 'mx-auto w-full max-w-[960px]'}>
        <DatabaseHeader
          collection={collection}
          schema={schema}
          config={viewConfig}
          onConfigChange={userChangeViewConfig}
          onCollectionUpdated={onCollectionUpdated}
          embedded={embedded}
          viewTabs={viewTabs}
          titleAction={titleAction}
          showColumns
        />
        <ActiveFilterChips
          filters={viewConfig.filters}
          onRemove={(idx) =>
            userChangeViewConfig({
              ...viewConfig,
              filters: viewConfig.filters.filter((_, i) => i !== idx),
            })
          }
        />
        {isMobile ? (
          <EntryCardList
            entries={entries}
            groups={groups}
            schema={schema}
            loading={loadingEntries}
            error={entriesError}
            onCreate={readOnly ? undefined : handleMobileCreate}
            actions={entryActions}
          />
        ) : (
        <div
          ref={scrollParentRef}
          // Embedded, the table is pulled left by exactly one cell's
          // horizontal padding (`px-3` = 12px) so the FIRST COLUMN'S TEXT
          // lands on the same left edge as the paragraphs above and below
          // it. Without this the column sits 12px in, and that single
          // misalignment is what makes an inline database read as a box
          // dropped into the page instead of part of it. The row's hover
          // tint then bleeds those 12px into the margin, which is the
          // intended effect — the highlight belongs to the row, not to a
          // frame.
          className={
            embedded
              ? '-ml-3 overflow-x-auto'
              : 'max-h-[calc(100vh-220px)] overflow-auto rounded-lg border border-border'
          }
        >
          <table
            className="w-full border-collapse text-sm"
            role="table"
            aria-label={t('table.ariaLabel')}
            // Code-review fix: count = header (1) + entries + group
            // headers (when groupBy active) + inline-new row (when open).
            // Padding spacers from the virtualizer are aria-hidden so
            // they don't count toward this total.
            aria-rowcount={
              1 +
              entries.length +
              (groups?.length ?? 0) +
              (inlineRowOpen ? 1 : 0)
            }
          >
            <thead>
              {/* Embedded, the header keeps its divider but loses the
                  tinted fill: a grey band that stops short of the text
                  column's right edge draws the top of a rectangle, and
                  that rectangle is the last thing making an inline
                  database look like a box set into the page. */}
              <tr
                className={
                  embedded
                    ? 'border-b border-border'
                    : 'border-b border-border bg-muted/30'
                }
              >
                {columns.map((property: Property, index) => (
                  <th
                    key={property.name}
                    scope="col"
                    className="p-0 text-left text-xs font-medium text-muted-foreground"
                  >
                    {readOnly ? (
                      <span className="block truncate px-3 py-2">{property.name}</span>
                    ) : (
                      <PropertyEditor
                        collectionId={collection.id}
                        existingSchema={schema}
                        onPropertyAdded={onCollectionUpdated}
                        editingProperty={property}
                        onPropertyDeleted={
                          !viewSource.canEditSchema || index === 0
                            ? undefined
                            : (updated, deleted) => {
                                // The server already cleaned the stored
                                // views: forget it on screen, no save.
                                setViewConfig((c) => forgetProperty(c, deleted))
                                onCollectionUpdated(updated)
                              }
                        }
                        headerMenu={
                          <ColumnHeaderMenu
                            property={property}
                            config={viewConfig}
                            onConfigChange={userChangeViewConfig}
                            canHide={index > 0}
                          />
                        }
                      />
                    )}
                  </th>
                ))}
              </tr>
            </thead>
            <tbody>
              {loadingEntries && entries.length === 0 && (
                <tr>
                  <td
                    colSpan={columns.length}
                    className="px-3 py-2 text-xs text-muted-foreground"
                  >
                    {t('table.loading')}
                  </td>
                </tr>
              )}
              {entriesError && (
                <tr>
                  <td
                    colSpan={columns.length}
                    className="px-3 py-2 text-xs text-destructive"
                  >
                    {entriesError}
                  </td>
                </tr>
              )}
              {useVirtualization ? (
                <>
                  {paddingTop > 0 && (
                    <tr aria-hidden="true">
                      <td colSpan={columns.length} style={{ height: paddingTop }} />
                    </tr>
                  )}
                  {virtualItems.map((vi) =>
                    renderRow(
                      entries[vi.index],
                      columns,
                      handleCellCommit,
                      resolvedRelations,
                      collection.id,
                      entryActions,
                      readOnly,
                      // Header is row 1, entries start at 2; absolute
                      // index across the virtual list, not the visible
                      // window (screen-readers use this to announce
                      // "row N of M" with M = aria-rowcount).
                      vi.index + 2,
                    ),
                  )}
                  {paddingBottom > 0 && (
                    <tr aria-hidden="true">
                      <td colSpan={columns.length} style={{ height: paddingBottom }} />
                    </tr>
                  )}
                </>
              ) : groups === null ? (
                entries.map((entry, idx) =>
                  renderRow(
                    entry,
                    columns,
                    handleCellCommit,
                    resolvedRelations,
                    collection.id,
                    entryActions,
                    readOnly,
                    idx + 2,
                  ),
                )
              ) : (
                (() => {
                  // Code-review fix: thread a running aria-rowindex across
                  // group headers + entries so screen-readers can announce
                  // "row N of M" coherently in groupBy mode.
                  let runningIdx = 1
                  return groups.map((group, groupIdx) => {
                    const expanded = !collapsedGroups.has(group.value)
                    runningIdx += 1
                    const headerIdx = runningIdx
                    return (
                      <Fragment key={`group-${groupIdx}`}>
                        <tr
                          role="rowheader"
                          aria-expanded={expanded}
                          aria-rowindex={headerIdx}
                          className="border-t border-border bg-muted/20"
                        >
                          <th
                            colSpan={columns.length}
                            className="px-3 py-1.5 text-left text-xs font-medium text-foreground"
                          >
                            <button
                              type="button"
                              onClick={() => toggleGroup(group.value)}
                              className="inline-flex items-center gap-1.5 rounded px-1 py-0.5 hover:bg-muted focus:outline-none focus:ring-2 focus:ring-ring"
                              aria-label={t('table.toggleGroupAriaLabel', { name: group.value })}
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
                          group.entries.map((entry) => {
                            runningIdx += 1
                            return renderRow(
                              entry,
                              columns,
                              handleCellCommit,
                              resolvedRelations,
                              collection.id,
                              entryActions,
                              readOnly,
                              runningIdx,
                            )
                          })}
                      </Fragment>
                    )
                  })
                })()
              )}
              {/* Story 4.4 — no inline entry creation on the read-only
                  guest surface. */}
              {readOnly ? null : inlineRowOpen ? (
                <InlineNewRow
                  key={inlineRowKey}
                  schema={columns}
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
                    colSpan={columns.length}
                    className="px-3 py-2 text-left text-xs text-muted-foreground"
                  >
                    <button
                      type="button"
                      className="rounded px-1 py-0.5 hover:bg-muted hover:text-foreground focus:outline-none focus:ring-2 focus:ring-ring"
                      aria-label={t('table.newEntryAriaLabel')}
                      onClick={() => {
                        setInlineRowOpen(true)
                        setInlineRowError(null)
                      }}
                    >
                      {t('table.newEntry')}
                    </button>
                  </td>
                </tr>
              )}
            </tbody>
            <TableFooter
              collection={collection}
              // The view's visible columns, not the whole schema: one
              // footer cell per header cell, even with hidden columns.
              schema={columns}
              filters={viewConfig.filters}
              entries={entries}
              onCollectionUpdated={onCollectionUpdated}
              readOnly={readOnly}
            />
          </table>
        </div>
        )}
      </div>
    </div>
  )
}

function renderRow(
  entry: Block,
  schema: Property[],
  onCellCommit: (entry: Block, name: string, value: unknown) => Promise<void>,
  resolvedRelations: Map<string, Block | null>,
  collectionId: string,
  entryActions: EntryActions,
  readOnly: boolean,
  ariaRowIndex?: number,
) {
  return (
    <tr
      key={entry.id}
      className="border-t border-border"
      aria-rowindex={ariaRowIndex}
    >
      {schema.map((property, idx) => {
        // Story 2.10 — Relation cells need the pre-resolved target Block
        // (or null/undefined for "fetch in flight") looked up from the
        // batched cache held by TableView.
        let resolvedTarget: Block | null | undefined
        if (property.type === 'relation') {
          const stored = readEntryValue(entry, property.name)
          if (typeof stored === 'string' && stored) {
            resolvedTarget = resolvedRelations.has(stored)
              ? resolvedRelations.get(stored)
              : undefined
          }
        }
        return (
          <td key={property.name} className="p-0 align-middle">
            {idx === 0 ? (
              <TitleCell entry={entry} actions={entryActions} />
            ) : (
              <CellRenderer
                property={property}
                value={readEntryValue(entry, property.name)}
                onCommit={(v) => void onCellCommit(entry, property.name, v)}
                ariaLabel={i18n.t('database:table.cellAriaLabel', {
                  property: property.name,
                  title: blockTitle(entry, i18n.t('common:untitled')),
                })}
                resolvedRelationTarget={resolvedTarget}
                sourceEntryId={entry.id}
                sourceCollectionId={collectionId}
                readOnly={readOnly}
              />
            )}
          </td>
        )
      })}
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


