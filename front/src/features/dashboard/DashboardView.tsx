import { useCallback, useEffect, useMemo, useRef, useState } from 'react'
import { LayoutGrid, Plus } from 'lucide-react'
import { useLocation, useNavigate, useParams } from 'react-router'
import { useTranslation } from 'react-i18next'
import { toast } from 'sonner'
import { ApiError, getBlocksByIds, getPage, patchLayout } from '@/lib/api'
import {
  parseDashboardLayout,
  type Block,
  type WidgetLayoutEntry,
} from '@/lib/types'
import { blockTitle, errorMessage } from '@/lib/utils'
import { apiErrorMessage } from '@/lib/errorMessages'
import { useBlockChangeSubscription } from '@/lib/useBlockChangeSubscription'
import { flush, queueSave, serializeField } from '@/lib/saveQueue'
import { VaultVersionMarker } from '@/features/offline/VaultVersionMarker'
import { DashboardGrid } from './DashboardGrid'
import { EditLayoutToolbar } from './EditLayoutToolbar'
import { WidgetPicker } from './WidgetPicker'
import { ShareDialog, useEffectiveRole } from '@/features/permissions'
import { ReadOnlyBadge } from '@/components/ReadOnlyBadge'
import { Button } from '@/components/ui/button'
import { blockIcon, effectiveAtLeast, isConfirmedReader } from '@/lib/types'
import { useDocumentTitle } from '@/lib/documentTitle'

const TITLE_AUTOSAVE_DELAY = 500

interface DashboardViewProps {
  /**
   * Mirror of PageView's `onPageUpdated` — App.tsx uses it to keep its
   * in-memory `pages` list in sync so the sidebar label refreshes
   * immediately after a title rename. Optional so future callers
   * without that need can omit it.
   */
  onPageUpdated?: (block: Block) => void
  /**
   * Story 3.6 — when true, the title input becomes a static `<h1>`,
   * the `+ Widget` and `Edit layout` chrome is suppressed, the
   * focusTitle effect and title autosave are short-circuited, and the
   * `<main>` wrapper goes full-bleed (no max-width cap). Forwarded to
   * `<DashboardGrid>` which in turn threads it down to
   * `<WidgetFrame>` (header menu off) and the widget bodies (Calendar /
   * List nav-suppression + QuickAddInput 66 px touch target). Default
   * `false`; existing `/dashboard/:id` callers keep their behaviour.
   */
  wallMode?: boolean
  /** access/register-devices — a read-only wall display: no quick-add
   *  in list widgets. Default `false`. */
  readOnly?: boolean
  /** Story 4.4 — block id override for the guest surface (no `:id`
   *  route param under `/share/:token`). */
  blockId?: string
}

/**
 * Story 3.2 — `DashboardView` is the route-level component for
 * `/dashboard/:id`. Story 3.1 shipped the empty grid + title autosave;
 * Story 3.2 adds widget composition:
 *
 *   - `parseDashboardLayout` derives the typed entry list from
 *     `block.properties.layout` (filters out malformed entries).
 *   - A batched `getBlocksByIds` call resolves data source titles for
 *     non-Text widgets (Story 2.10 carryover); the resolved
 *     `Map<id, Block>` flows down to `<WidgetFrame>`.
 *   - A per-dashboard `useBlockChangeSubscription` watches UPDATE
 *     events for our `id` and refetches the canonical layout (cross-
 *     tab widget sync).
 *   - `applyServerBlock` is the centralised "after a widget mutation
 *     succeeded, replace the in-memory block AND keep the title
 *     autosave's `lastSavedTitle.current` in sync" helper. Three
 *     callers: WidgetPicker, WidgetFrame (remove), WidgetConfigDialog
 *     (patch).
 *   - `+ Widget` header button shows when at least one widget exists
 *     (the empty-state CTA covers the zero-widget case).
 */
export function DashboardView({
  onPageUpdated,
  wallMode = false,
  readOnly: readOnlyProp = false,
  blockId,
}: DashboardViewProps = {}) {
  const { id: routeId } = useParams<{ id: string }>()
  const id = blockId ?? routeId
  const { t } = useTranslation('dashboard')
  const navigate = useNavigate()
  const location = useLocation() as { state?: { focusTitle?: boolean } | null }
  const [block, setBlock] = useState<Block | null>(null)
  const [loading, setLoading] = useState(true)
  // The server's translated wording for a failed load, '' when none is
  // known (the generic text is picked at render, in the current language).
  const [error, setError] = useState<string | null>(null)
  const [title, setTitle] = useState('')
  // Story 4.3 — Share dialog state. Suppressed in wallMode (read-only
  // household surface — the wall is not the place to grant access).
  const [shareOpen, setShareOpen] = useState(false)
  const effectiveRole = useEffectiveRole(wallMode ? null : (id ?? null))
  const canShare = !wallMode && effectiveAtLeast(effectiveRole, 'admin')
  const readOnly = readOnlyProp || isConfirmedReader(effectiveRole)
  const [dataSources, setDataSources] = useState<Map<string, Block | null>>(
    () => new Map(),
  )
  const [sourcesFailed, setSourcesFailed] = useState(false)
  const [sourcesTry, setSourcesTry] = useState(0)
  // Story 3.4 — edit-mode state machine. `editingDraft` holds the
  // user's pending geometry edits; `editMode` toggles the layout
  // editor surface. `editModeRef` is read by the realtime subscription
  // callback (memoised on `[id, refetchDashboard]` — does not see the
  // latest `editMode` state directly).
  const [editMode, setEditMode] = useState(false)
  const [editingDraft, setEditingDraft] = useState<WidgetLayoutEntry[] | null>(
    null,
  )
  const [savingLayout, setSavingLayout] = useState(false)
  const editModeRef = useRef(false)
  const titleRef = useRef<HTMLInputElement>(null)
  const lastSavedTitle = useRef('')
  const onPageUpdatedRef = useRef(onPageUpdated)

  useEffect(() => {
    editModeRef.current = editMode
  }, [editMode])

  useEffect(() => {
    onPageUpdatedRef.current = onPageUpdated
  }, [onPageUpdated])

  // Story 3.2 AC10.3 — single helper. Replace the in-memory block
  // (e.g. after addWidget / patchWidget / refetch). Also resync
  // `lastSavedTitle.current` so the title-autosave debounce does not
  // race a server-side title sync arriving inside a widget mutation
  // response (AC10.2).
  const applyServerBlock = useCallback(
    (updated: Block) => {
      setBlock(updated)
      const t = blockTitle(updated, '')
      // Only overwrite the user-visible input when the local edit
      // matches the previously-known canonical title — otherwise the
      // user is mid-type and we'd erase their characters.
      setTitle((prev) => (prev === lastSavedTitle.current ? t : prev))
      lastSavedTitle.current = t
      onPageUpdatedRef.current?.(updated)
    },
    [],
  )

  useEffect(() => {
    if (!id) return
    setLoading(true)
    setError(null)
    // **Review patch P3** — reset edit-mode state on dashboard
    // navigation. Without this, switching `/dashboard/A` →
    // `/dashboard/B` while edit-mode is on keeps the stale
    // `editingDraft` array (whose ids don't exist on dashboard B);
    // a Done click would then 4xx with WIDGET_NOT_FOUND.
    setEditMode(false)
    setEditingDraft(null)
    editModeRef.current = false
    // A fast A → B switch can resolve A's fetch after B's: drop any
    // response for an id we already navigated away from, or A's title
    // and widgets would render under B's URL.
    let cancelled = false
    getPage(id)
      .then((b) => {
        if (cancelled) return
        setBlock(b)
        const t = blockTitle(b, '')
        setTitle(t)
        lastSavedTitle.current = t
      })
      .catch((e) => {
        if (!cancelled) setError(apiErrorMessage(e, 'dashboard') ?? '')
      })
      .finally(() => {
        if (!cancelled) setLoading(false)
      })
    return () => {
      cancelled = true
    }
  }, [id])

  // Auto-focus the title input when arriving via the rename route-state
  // pattern (mirrors PageView's `location.state.focusTitle`).
  useEffect(() => {
    // Story 3.6 — the wall surface renders a static <h1>; nothing to
    // focus, and we must not select() against a stale ref from a prior
    // editing-route mount.
    if (wallMode) return
    if (loading) return
    if (location.state?.focusTitle === true && titleRef.current) {
      titleRef.current.focus()
      titleRef.current.select()
    }
  }, [loading, location.state, wallMode])

  // Title autosave through the shared save queue (same contract as
  // PageView): debounced, flushed when leaving, kept and retried while
  // offline, rolled back only when the server refuses it.
  //
  // Keyed by the loaded block, not the route: when the user types into
  // dashboard A's title then navigates to B before the debounce
  // settles, `id` (from useParams) updates synchronously but `block`
  // lingers on A until B's getPage resolves — the rename stays on A.
  const loadedId = block?.id
  const currentLoadedIdRef = useRef(loadedId)
  currentLoadedIdRef.current = loadedId
  useEffect(() => {
    // Story 3.6 — wall surface has no title input; defence-in-depth so
    // a future input that ever sets `setTitle(...)` cannot PATCH from a
    // wall route.
    if (wallMode || readOnly || !loadedId) return
    const current = title
    if (current === lastSavedTitle.current) return
    queueSave(
      {
        blockId: loadedId,
        field: 'title',
        value: current,
        base: serializeField('title', lastSavedTitle.current),
      },
      {
        delay: TITLE_AUTOSAVE_DELAY,
        onSaved: (updated) => {
          if (currentLoadedIdRef.current === updated.id) {
            lastSavedTitle.current = current
            setBlock(updated)
          }
          onPageUpdatedRef.current?.(updated)
        },
        onRejected: () => {
          if (currentLoadedIdRef.current === loadedId) setTitle(lastSavedTitle.current)
          toast.error(t('view.renameFailed'), { duration: Infinity })
        },
      },
    )
  }, [loadedId, title, wallMode, readOnly, t])

  useEffect(() => {
    if (!loadedId) return
    return () => {
      void flush(loadedId, 'title')
    }
  }, [loadedId])

  // Story 3.2 — derive the typed entry list from the dashboard's
  // properties. Memoised on the block reference so unrelated re-renders
  // don't re-walk the layout array.
  const entries: WidgetLayoutEntry[] = useMemo(
    () => (block ? parseDashboardLayout(block.properties) : []),
    [block],
  )

  // Story 3.2 — batched `blocksByIds` resolution. Collect the unique
  // non-null `dataSourceId` set; one round-trip per visible-set
  // change. Stable JSON-string of sorted ids as the effect key so two
  // renders with the same set don't re-fire.
  const dataSourceIdsKey = useMemo(() => {
    const ids = new Set<string>()
    for (const e of entries) {
      if (e.dataSourceId) ids.add(e.dataSourceId)
    }
    return JSON.stringify(Array.from(ids).sort())
  }, [entries])

  useEffect(() => {
    const ids: string[] = JSON.parse(dataSourceIdsKey)
    if (ids.length === 0) {
      setDataSources((prev) => (prev.size === 0 ? prev : new Map()))
      return
    }
    let cancelled = false
    setSourcesFailed(false)
    getBlocksByIds(ids)
      .then((blocks) => {
        if (cancelled) return
        const next = new Map<string, Block | null>()
        for (const id of ids) next.set(id, null)
        for (const b of blocks) next.set(b.id, b)
        setDataSources(next)
      })
      .catch((err) => {
        if (cancelled) return
        // Each widget says so and offers to try again: no toast on top.
        setSourcesFailed(true)
        console.warn('Failed to resolve widget sources:', errorMessage(err, ''))
      })
    return () => {
      cancelled = true
    }
  }, [dataSourceIdsKey, sourcesTry])

  // Story 3.2 / 2.9 — per-dashboard subscription. UPDATE events on
  // our id refetch the canonical block (cross-tab widget sync).
  // INSERT / DELETE on dashboards are handled at the App.tsx level
  // (sidebar refresh).
  const refetchDashboard = useCallback(() => {
    if (!id) return
    getPage(id)
      .then(applyServerBlock)
      .catch((e) => {
        // Soft-fail; the next user action will retry.
        toast.error(apiErrorMessage(e, 'dashboard') ?? t('view.refreshFailed'), {
          duration: 5000,
        })
      })
  }, [applyServerBlock, id, t])

  useBlockChangeSubscription(
    useCallback(
      (event) => {
        if (!id) return
        if (event.id !== id) return
        if (event.eventType !== 'UPDATE') return
        // Story 3.4 AC8 — pause refetch while edit-mode is active so a
        // cross-tab UPDATE does not clobber the user's in-progress edits.
        // Done/Cancel re-enables the path; whichever side has the
        // freshest write wins (last-writer eventual-consistency).
        if (editModeRef.current) return
        refetchDashboard()
      },
      [id, refetchDashboard],
    ),
  )

  // Story 3.4 — edit-mode handlers.
  // **Review patch P7** — synchronously set `editModeRef.current`
  // alongside each state update. The `useEffect([editMode])` sync
  // happens AFTER render, leaving a one-tick window where a
  // subscription event reads stale `editModeRef.current = false` and
  // clobbers the just-entered draft via refetch.
  const handleEnterEditMode = useCallback(() => {
    setEditingDraft(entries)
    setEditMode(true)
    editModeRef.current = true
  }, [entries])

  const handleGeometryChange = useCallback(
    (
      widgetId: string,
      geom: { x: number; y: number; w: number; h: number },
    ) => {
      setEditingDraft((prev) =>
        prev
          ? prev.map((e) =>
              e.id === widgetId
                ? { ...e, x: geom.x, y: geom.y, w: geom.w, h: geom.h }
                : e,
            )
          : prev,
      )
    },
    [],
  )

  const handleCancelLayout = useCallback(() => {
    setEditingDraft(null)
    setEditMode(false)
    editModeRef.current = false
  }, [])

  const handleSaveLayout = useCallback(async () => {
    if (!block || !editingDraft) return
    if (savingLayout) return
    setSavingLayout(true)
    try {
      const payload = editingDraft.map((e) => ({
        id: e.id,
        x: e.x,
        y: e.y,
        w: e.w,
        h: e.h,
      }))
      const updated = await patchLayout(block.id, payload)
      applyServerBlock(updated)
      setEditingDraft(null)
      setEditMode(false)
      editModeRef.current = false
      toast.success(t('view.layoutSaved'))
    } catch (err) {
      if (err instanceof ApiError && err.code === 'VALIDATION_ERROR_WIDGET_NOT_FOUND') {
        // Cross-tab race: a widget the user was editing was removed.
        // Force-exit edit-mode and refetch the canonical layout.
        toast.error(t('view.widgetGone'))
        setEditingDraft(null)
        setEditMode(false)
        editModeRef.current = false
        refetchDashboard()
      } else if (err instanceof ApiError && err.code === 'VALIDATION_ERROR_LAYOUT_ENTRY_GEOMETRY') {
        toast.error(t('view.outOfBounds'), {
          duration: Infinity,
        })
        // Stay in edit-mode so the user can fix and retry.
      } else if (err instanceof ApiError && err.code === 'VALIDATION_ERROR_LAYOUT_DUPLICATE_ID') {
        // **Review patch P5** — defence-in-depth on the bulk endpoint's
        // server-side dedup; not realistically reachable from the
        // client (we never patch the same id twice in one body), but
        // surface a clear message instead of the generic toast.
        toast.error(t('view.duplicateId'), {
          duration: Infinity,
        })
        setEditingDraft(null)
        setEditMode(false)
        editModeRef.current = false
        refetchDashboard()
      } else if (
        err instanceof ApiError &&
        (err.code === 'VALIDATION_ERROR_WIDGET_CONFIG_TEXT' ||
          err.code === 'VALIDATION_ERROR_WIDGET_CONFIG_LIST' ||
          err.code === 'VALIDATION_ERROR_WIDGET_CONFIG_METRICS' ||
          err.code === 'VALIDATION_ERROR_WIDGET_CONFIG_CALENDAR' ||
          err.code === 'VALIDATION_ERROR_WIDGET_DATA_SOURCE_INVALID' ||
          err.code === 'VALIDATION_ERROR_WIDGET_DATA_SOURCE_TYPE')
      ) {
        // **Review patch P5** — these codes are pre-existing per-widget
        // failures. The bulk endpoint itself only enforces geometry,
        // but a future extension could surface them. Show a clear
        // toast pointing back to the per-widget Configure dialog
        // instead of the generic "Failed to save layout".
        toast.error(t('view.invalidConfig'), { duration: Infinity })
      } else {
        toast.error(apiErrorMessage(err, 'dashboard') ?? t('view.saveLayoutFailed'), {
          duration: Infinity,
        })
      }
    } finally {
      setSavingLayout(false)
    }
  }, [applyServerBlock, block, editingDraft, refetchDashboard, savingLayout, t])

  const handleBack = useCallback(() => navigate('/'), [navigate])

  // The tab names the dashboard as its title shows it, the wall's too.
  const shownDashboard = !loading && error === null && block?.type === 'dashboard' ? block : null
  useDocumentTitle(shownDashboard ? title || t('view.untitled') : null, {
    icon: shownDashboard ? blockIcon(shownDashboard) : null,
  })

  if (loading) {
    return (
      <div
        className="flex flex-1 items-center justify-center text-muted-foreground"
        aria-busy="true"
        aria-live="polite"
      >
        {t('view.loading')}
      </div>
    )
  }

  if (error !== null) {
    return (
      <div className="flex flex-1 items-center justify-center text-muted-foreground">
        <p>{error || t('view.loadFailed')}</p>
      </div>
    )
  }

  if (!block) {
    return (
      <div className="flex flex-1 flex-col items-center justify-center gap-3 text-muted-foreground">
        <p>{t('view.notFound')}</p>
        <button
          type="button"
          onClick={handleBack}
          className="text-sm text-primary underline-offset-4 hover:underline"
        >
          {t('view.backHome')}
        </button>
      </div>
    )
  }

  if (block.type !== 'dashboard') {
    return (
      <div className="flex flex-1 flex-col items-center justify-center gap-3 text-muted-foreground">
        <p>{t('view.notDashboard')}</p>
        <button
          type="button"
          onClick={handleBack}
          className="text-sm text-primary underline-offset-4 hover:underline"
        >
          {t('view.backHome')}
        </button>
      </div>
    )
  }

  return (
    <main
      className={
        wallMode
          ? 'flex flex-1 flex-col overflow-y-auto px-6 py-4'
          : 'flex flex-1 flex-col overflow-y-auto px-4 py-8 md:px-12 md:py-12'
      }
    >
      <div
        className={
          wallMode
            ? 'flex w-full flex-col gap-6'
            : 'mx-auto flex w-full max-w-[1280px] flex-col gap-8'
        }
      >
        {wallMode ? (
          <header role="banner" className="flex flex-col gap-2">
            <h1 className="text-3xl font-bold">
              {title || t('view.untitled')}
            </h1>
            {/* platform/work-offline — a wall shown from its own copy. */}
            <VaultVersionMarker blockId={id} />
          </header>
        ) : (
          <header role="banner" className="flex flex-col gap-2">
            <div className="flex items-center justify-between gap-4">
              {readOnly ? (
                <p className="min-w-0 flex-1 truncate text-3xl font-bold" aria-hidden="true">
                  {title || t('view.untitled')}
                </p>
              ) : (
                <input
                  ref={titleRef}
                  type="text"
                  value={title}
                  onChange={(e) => setTitle(e.target.value)}
                  placeholder={t('view.untitled')}
                  aria-label={t('view.titleAriaLabel')}
                  className="min-w-0 flex-1 truncate bg-transparent text-3xl font-bold outline-none focus:ring-0"
                />
              )}
              {readOnly && <ReadOnlyBadge />}
              {/* Story 3.2 AC10 — `+ Widget` header CTA only shows when
               *  the layout already has at least one widget. The empty-
               *  state's CTA covers the zero-widget case.
               *  Story 3.4 — in edit-mode, swap the CTA for the layout
               *  toolbar (Done / Cancel). The "Edit layout" trigger
               *  itself is hidden below `md:` (mobile single-column
               *  flow). */}
              {entries.length > 0 && !editMode && !readOnly && (
                <div className="flex shrink-0 items-center gap-2">
                  {canShare && (
                    <Button
                      variant="ghost"
                      size="sm"
                      onClick={() => setShareOpen(true)}
                      data-testid="dashboard-share-trigger"
                    >
                      {t('view.share')}
                    </Button>
                  )}
                  <WidgetPicker
                    dashboardId={block.id}
                    onWidgetAdded={applyServerBlock}
                    triggerLabel={
                      <span className="inline-flex items-center gap-1">
                        <Plus size={14} aria-hidden /> {t('view.addWidget')}
                      </span>
                    }
                    triggerAriaLabel={t('view.addWidgetAriaLabel')}
                    triggerClassName="inline-flex shrink-0 items-center gap-1 rounded-md border border-border bg-background px-3 py-1.5 text-sm font-medium hover:bg-muted focus:outline-none focus:ring-1 focus:ring-ring"
                  />
                  <button
                    type="button"
                    onClick={handleEnterEditMode}
                    aria-label={t('view.editLayout')}
                    className="hidden shrink-0 items-center gap-1 rounded-md border border-border bg-background px-3 py-1.5 text-sm font-medium hover:bg-muted focus:outline-none focus:ring-1 focus:ring-ring md:inline-flex"
                  >
                    <LayoutGrid size={14} aria-hidden /> {t('view.editLayout')}
                  </button>
                </div>
              )}
              {editMode && (
                <EditLayoutToolbar
                  saving={savingLayout}
                  onSave={() => void handleSaveLayout()}
                  onCancel={handleCancelLayout}
                />
              )}
            </div>
            <h1 className="sr-only">{title || t('view.untitled')}</h1>
          </header>
        )}
        <DashboardGrid
          entries={editMode && editingDraft ? editingDraft : entries}
          dataSources={dataSources}
          onRetrySources={sourcesFailed ? () => setSourcesTry((n) => n + 1) : undefined}
          dashboardId={block.id}
          onWidgetPatched={applyServerBlock}
          onWidgetRemoved={refetchDashboard}
          editMode={editMode}
          onGeometryChange={handleGeometryChange}
          wallMode={wallMode}
          readOnly={readOnly}
        />
        {id && !wallMode && (
          <ShareDialog
            open={shareOpen}
            onOpenChange={setShareOpen}
            objectId={id}
            objectKindLabel="dashboard"
          />
        )}
      </div>
    </main>
  )
}
