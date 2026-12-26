import { useCallback, useRef, useState, type CSSProperties, type KeyboardEvent } from 'react'
import { useDraggable } from '@dnd-kit/core'
import { CSS } from '@dnd-kit/utilities'
import { useTranslation } from 'react-i18next'
import { Link } from 'react-router'
import { MoreHorizontal } from 'lucide-react'
import { toast } from 'sonner'
import { ItemMenu, ItemMenuItem } from '@/components/ui/item-menu'
import { Skeleton } from '@/components/ui/skeleton'
import { addWidget, ApiError, removeWidget } from '@/lib/api'
import { parseTextConfig, type Block, type WidgetLayoutEntry } from '@/lib/types'
import { blockTitle } from '@/lib/utils'
import { apiErrorMessage } from '@/lib/errorMessages'
import { parseLivePanel } from '@/lib/live'
import { CalendarWidgetBody } from './CalendarWidgetBody'
import { ListWidgetBody } from './ListWidgetBody'
import { PluginWidgetBody } from '@/features/plugins/PluginWidgetBody'
import { LiveWidgetBody } from './LiveWidgetBody'
import { MetricsWidgetBody } from './MetricsWidgetBody'
import { QuestionWidgetBody } from './QuestionWidgetBody'
import { TextWidgetBody } from './TextWidgetBody'
import { WidgetConfigDialog } from './WidgetConfigDialog'
import { LoadFailed } from './WidgetNotices'

interface WidgetFrameProps {
  /** The widget entry to render. */
  entry: WidgetLayoutEntry
  /** The resolved data source `Block`: `null` when the target id is
   * missing / soft-deleted or the widget has none, `undefined` while it is
   * not known yet. */
  dataSource: Block | null | undefined
  /** Set when the data sources could not be read: asks for them again. */
  onRetrySource?: () => void
  /** Identifier of the parent dashboard. */
  dashboardId: string
  /** Called after `removeWidget` succeeds — parent refetches the
   * canonical layout (per AC10.3 — never optimistic-only). */
  onRemoved?: () => void
  /** Called after `patchWidget` (via the config dialog) succeeds with
   * the updated dashboard `Block`. */
  onPatched?: (updated: Block) => void
  /** Story 3.4 — when true, render drag handle + resize corner, turn
   * off the header menu, freeze the body (`pointer-events: none`), enable
   * keyboard arrow-key positioning. Default `false`. */
  editMode?: boolean
  /** Story 3.4 — called once per gesture commit (drag-end, resize-end,
   * or arrow keypress). Carries the snapped geometry. The parent
   * (`<DashboardView>`) updates its `editingDraft` state. */
  onGeometryChange?: (
    widgetId: string,
    geom: { x: number; y: number; w: number; h: number },
  ) => void
  /** Story 3.6 — when true, the header menu (Configure / Remove) is
   * suppressed and the prop is forwarded to the body slot
   * (`<CalendarWidgetBody>` suppresses chip click navigation;
   * `<ListWidgetBody>` suppresses row click navigation and forwards
   * to `<QuickAddInput>` for the 66 px touch-target floor).
   * Default `false`. */
  wallMode?: boolean
  /** access/register-devices — forwarded to `<ListWidgetBody>` (no
   *  quick-add on a read-only device). Default `false`. */
  readOnly?: boolean
}

/** The heading a note starts with, when it is plain text and more follows:
 *  it names the widget better than "Text". */
function noteTitle(markdown: string): string | null {
  const [first, ...rest] = markdown.trimStart().split(/\r?\n/)
  const heading = /^#{1,3}\s+([^*_`[\]]+)$/.exec(first)
  return heading && rest.join('').trim() ? heading[1].trim() : null
}

/** Story 3.4 — clamp helpers shared by the keyboard arrow handlers. */
function clampMove(x: number, y: number, w: number, h: number) {
  return {
    x: Math.max(0, Math.min(12 - w * 3, x)),
    y: Math.max(0, Math.min(12 - h, y)),
    w,
    h,
  }
}
function clampResize(x: number, y: number, w: number, h: number) {
  // 1×1 to 4×4 (epic AC) + the corrected `x + w*3 ≤ 12` / `y + h ≤ 12`.
  const maxW = Math.max(1, Math.min(4, Math.floor((12 - x) / 3)))
  const maxH = Math.max(1, Math.min(4, 12 - y))
  return {
    x,
    y,
    w: Math.max(1, Math.min(maxW, w)),
    h: Math.max(1, Math.min(maxH, h)),
  }
}

/**
 * Story 3.2 → 3.4 — per-widget frame. Story 3.4 adds the edit-mode
 * affordance: the whole card drags, a resize arc hugs its corner, header menu off, body frozen,
 * keyboard arrows / Shift+arrows wired to the same `onGeometryChange`
 * the DnD `onDragEnd` calls.
 *
 * Configure and Remove open from the header: its "..." button, or the
 * item gestures of `platform/unify-item-menus` (right-click, long press,
 * Shift+F10). Only the header carries the menu: the body holds its own
 * controls (entry rows, quick-add input) whose right-click must stay
 * theirs. The menu is off in edit mode (a long press there means drag) and
 * in wall mode.
 */
export function WidgetFrame({
  entry,
  dataSource,
  onRetrySource,
  dashboardId,
  onRemoved,
  onPatched,
  editMode = false,
  onGeometryChange,
  wallMode = false,
  readOnly = false,
}: WidgetFrameProps) {
  const { t } = useTranslation(['dashboard', 'common'])
  const [configOpen, setConfigOpen] = useState(false)
  const [removing, setRemoving] = useState(false)
  // Configure opens a dialog: the closing menu must not pull focus
  // back to the header, or the dialog would lose it.
  const configureChosen = useRef(false)
  const menuButtonRef = useRef<HTMLButtonElement>(null)
  const menuEnabled = !editMode && !wallMode && !readOnly

  // Story 3.4 — drag + resize hooks. Both stay mounted unconditionally
  // (rules of hooks); the `disabled` flag short-circuits when edit-mode
  // is off. The `data` payload tells the `<DashboardGrid>` `onDragEnd`
  // handler what kind of gesture this is + which widget owns it.
  const dragHandle = useDraggable({
    id: `${entry.id}::move`,
    disabled: !editMode,
    data: { kind: 'move' as const, widgetId: entry.id },
  })
  const resizeHandle = useDraggable({
    id: `${entry.id}::resize`,
    disabled: !editMode,
    data: { kind: 'resize' as const, widgetId: entry.id },
  })

  // Text, question, live and plugin widgets have no data source.
  const isTextKind = ['text', 'question', 'live', 'plugin'].includes(entry.type)
  const livePanel = entry.type === 'live' ? parseLivePanel(entry.config) : null
  const kindLabel = livePanel ? t(`live.panel.${livePanel}.label`) : t(`widgetType.${entry.type}.label`)
  // A panel that comes down to one number (`panelBody` in
  // `LiveWidgetBody.tsx`): less room around it, and two side by side on a
  // phone (`index.css`).
  const isGlance = entry.w === 1 && livePanel !== null && ['jellyfin', 'netbird', 'minecraft', 'music'].includes(livePanel)
  const sourceLabel = isTextKind
    ? null
    : dataSource
      ? blockTitle(dataSource, t('common:untitledDatabase'))
      : dataSource === undefined
        ? t('frame.loading')
        : t('frame.unknownSource')
  const heading = entry.type === 'text' ? noteTitle(parseTextConfig(entry.config).markdown) : null
  const title = sourceLabel ?? heading ?? kindLabel

  const handleRemove = useCallback(async () => {
    if (removing) return
    setRemoving(true)
    try {
      await removeWidget(dashboardId, entry.id)
      toast.success(t('frame.removed'), {
        action: {
          label: t('common:actions.undo'),
          onClick: () => {
            void addWidget(dashboardId, {
              type: entry.type,
              dataSourceId: entry.dataSourceId,
              // **Review patch P8** — preserve the user's per-type
              // customisations (markdown / aggregate / dateProperty)
              // when re-creating the widget through Undo. Without this,
              // an undo on a Text widget with markdown reset the body
              // to the empty seed.
              config: entry.config,
              spot: { x: entry.x, y: entry.y, w: entry.w, h: entry.h },
            })
              .then((updated) => onPatched?.(updated))
              .catch((err) => {
                toast.error(apiErrorMessage(err, 'dashboard') ?? t('frame.undoFailed'), {
                  duration: Infinity,
                })
              })
          },
        },
      })
      onRemoved?.()
    } catch (err) {
      if (err instanceof ApiError && err.code === 'VALIDATION_ERROR_WIDGET_NOT_FOUND') {
        toast.error(t('frame.alreadyRemoved'))
        onRemoved?.()
      } else if (err instanceof ApiError && err.code === 'NOT_FOUND') {
        toast.error(t('frame.dashboardGone'))
        onRemoved?.()
      } else {
        toast.error(apiErrorMessage(err, 'dashboard') ?? t('frame.removeFailed'), {
          duration: Infinity,
        })
      }
    } finally {
      setRemoving(false)
    }
  }, [
    dashboardId,
    entry,
    onPatched,
    onRemoved,
    removing,
    t,
  ])

  // Story 3.4 AC9 — keyboard alternatives. ArrowKeys move 1 cell;
  // Shift+ArrowKeys resize 1 cell. All clamped per the same rules
  // backend `validate_geometry_fields` enforces.
  const handleKeyDown = useCallback(
    (e: KeyboardEvent<HTMLElement>) => {
      if (!editMode) return
      if (e.key === 'Escape') {
        ;(e.currentTarget as HTMLElement).blur()
        e.preventDefault()
        return
      }
      if (
        e.key !== 'ArrowLeft' &&
        e.key !== 'ArrowRight' &&
        e.key !== 'ArrowUp' &&
        e.key !== 'ArrowDown'
      ) {
        return
      }
      e.preventDefault()
      const dxMove = e.key === 'ArrowRight' ? 1 : e.key === 'ArrowLeft' ? -1 : 0
      const dyMove = e.key === 'ArrowDown' ? 1 : e.key === 'ArrowUp' ? -1 : 0
      if (e.shiftKey || (e.target as HTMLElement).hasAttribute('data-resize-handle')) {
        // Resize: ArrowRight/Left = w±1; ArrowDown/Up = h±1.
        const next = clampResize(
          entry.x,
          entry.y,
          entry.w + dxMove,
          entry.h + dyMove,
        )
        if (next.w === entry.w && next.h === entry.h) return
        onGeometryChange?.(entry.id, next)
      } else {
        const next = clampMove(
          entry.x + dxMove,
          entry.y + dyMove,
          entry.w,
          entry.h,
        )
        if (next.x === entry.x && next.y === entry.y) return
        onGeometryChange?.(entry.id, next)
      }
    },
    [editMode, entry, onGeometryChange],
  )

  // Positional aria-label suffix in edit-mode (AC9.1 — screen reader
  // narration of column / row / size after each move). Outside of
  // edit-mode the existing concise label survives unchanged.
  const baseAria = sourceLabel
    ? t('frame.ariaLabel', { kind: kindLabel, source: sourceLabel })
    : t('frame.ariaLabelNoSource', { kind: kindLabel })
  const ariaLabel = editMode
    ? t('frame.position', {
        label: baseAria,
        column: entry.x + 1,
        row: entry.y + 1,
        width: entry.w * 3,
        count: entry.h,
      })
    : baseAria

  // Story 3.3 AC10 — explicit positioning. Defensive clamp on `colSpan`
  // protects against off-grid stale rows that pre-date the corrected
  // `x + w*3 ≤ 12` rule (Story 3.4 AC2.4).
  const colStart = Math.max(0, Math.min(11, entry.x)) + 1
  const rowStart = Math.max(0, Math.min(11, entry.y)) + 1
  const colSpan = Math.max(1, Math.min(12 - (colStart - 1), entry.w * 3))
  const rowSpan = Math.max(1, Math.min(12, entry.h))

  // Story 3.4 — drag preview transform via dnd-kit's `transform`. While
  // the user drags the body, we apply a CSS transform so the widget
  // tracks the pointer; on release the snap math commits the geometry
  // and the transform is cleared.
  const dragStyle: CSSProperties = dragHandle.transform
    ? {
        transform: `${CSS.Translate.toString(dragHandle.transform)} scale(1.03)`,
        zIndex: 10,
      }
    : {}

  return (
    <>
      <section
        ref={dragHandle.setNodeRef}
        // Hook for the phone stacking rule in `index.css`: the inline grid
        // placement below is desktop-only.
        data-widget-frame={isGlance ? 'glance' : ''}
        data-widget-id={entry.id}
        data-jiggle={(editMode && !dragHandle.isDragging && !resizeHandle.isDragging) || undefined}
        {...(editMode ? dragHandle.listeners : undefined)}
        role="region"
        aria-label={ariaLabel}
        aria-live={editMode ? 'polite' : undefined}
        tabIndex={editMode ? 0 : undefined}
        onKeyDown={handleKeyDown}
        className={`relative flex flex-col rounded-2xl border border-border bg-card transition-shadow focus:outline-none focus-visible:ring-2 focus-visible:ring-ring ${isGlance ? 'p-3' : 'p-4'} ${dragHandle.isDragging ? 'cursor-grabbing shadow-2xl' : 'shadow-sm'} ${editMode ? 'touch-manipulation select-none' : ''} ${editMode && !dragHandle.isDragging ? 'cursor-grab' : ''}`}
        style={{
          gridColumnStart: colStart,
          gridColumnEnd: `span ${colSpan}`,
          gridRowStart: rowStart,
          gridRowEnd: `span ${rowSpan}`,
          // The resize arc sits on the card's edge: painting must reach past it.
          contain: editMode ? 'layout' : 'layout paint',
          ...dragStyle,
        }}
      >
        <ItemMenu
          disabled={!menuEnabled}
          finalFocus={() => {
            const back = !configureChosen.current
            configureChosen.current = false
            return back && menuButtonRef.current
          }}
          render={
            <header className="flex shrink-0 items-center justify-between gap-2">
              <h2 className="min-w-0 truncate text-sm font-medium">
                {dataSource && !editMode && !wallMode ? (
                  <Link
                    to={`/database/${dataSource.id}`}
                    title={t('frame.openSource', { database: title })}
                    className="rounded underline-offset-4 hover:underline focus:outline-none focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-ring"
                  >
                    {title}
                  </Link>
                ) : (
                  title
                )}
              </h2>
              {menuEnabled && (
                <button
                  ref={menuButtonRef}
                  type="button"
                  aria-haspopup="menu"
                  aria-label={t('frame.menuAriaLabel')}
                  onClick={(e) => {
                    // The header's own menu, opened under the button.
                    const rect = e.currentTarget.getBoundingClientRect()
                    e.currentTarget.dispatchEvent(
                      new MouseEvent('contextmenu', {
                        bubbles: true,
                        cancelable: true,
                        clientX: rect.left,
                        clientY: rect.bottom,
                      }),
                    )
                  }}
                  className="-my-1 -mr-1.5 flex size-7 shrink-0 items-center justify-center rounded-md text-muted-foreground hover:bg-muted hover:text-foreground focus:outline-none focus-visible:ring-2 focus-visible:ring-ring pointer-coarse:-my-3 pointer-coarse:-mr-3 pointer-coarse:size-11"
                >
                  <MoreHorizontal size={16} aria-hidden />
                </button>
              )}
            </header>
          }
        >
          {/* Nothing to configure on a pinned question, a live or a plugin
           *  panel: add another. */}
          {!['question', 'live', 'plugin'].includes(entry.type) && (
            <ItemMenuItem
              onClick={() => {
                configureChosen.current = true
                setConfigOpen(true)
              }}
              aria-label={t('frame.configureAriaLabel')}
            >
              {t('frame.configure')}
            </ItemMenuItem>
          )}
          <ItemMenuItem
            variant="destructive"
            onClick={() => void handleRemove()}
            aria-label={t('frame.removeAriaLabel')}
            disabled={removing}
          >
            {t('frame.remove')}
          </ItemMenuItem>
        </ItemMenu>
        {/* Story 3.3 AC4 — body slot dispatches on `entry.type`. Story
         *  3.4 — in edit-mode the body wrapper is `pointer-events: none`
         *  + `aria-hidden` so chip clicks / QuickAddInput opens
         *  cannot fire while the user lays out the dashboard. */}
        <div
          className={`${isGlance ? '' : 'mt-2'} min-h-0 flex-1 overflow-hidden ${editMode ? 'pointer-events-none' : ''}`}
          aria-hidden={editMode || undefined}
          inert={editMode}
        >
          {entry.dataSourceId && dataSource === undefined ? (
            onRetrySource ? (
              <LoadFailed message={t('frame.sourcesFailed')} onRetry={onRetrySource} />
            ) : (
              <Skeleton className="h-4 w-2/3" />
            )
          ) : entry.type === 'list' ? (
            <ListWidgetBody
              entry={entry}
              dataSource={dataSource ?? null}
              wallMode={wallMode}
              readOnly={readOnly}
            />
          ) : entry.type === 'metrics' ? (
            <MetricsWidgetBody entry={entry} dataSource={dataSource ?? null} wallMode={wallMode} />
          ) : entry.type === 'calendar' ? (
            <CalendarWidgetBody
              entry={entry}
              dataSource={dataSource ?? null}
              dashboardId={dashboardId}
              onPatched={onPatched}
              wallMode={wallMode}
              readOnly={readOnly}
            />
          ) : entry.type === 'question' ? (
            <QuestionWidgetBody entry={entry} unavailable={wallMode} />
          ) : entry.type === 'live' ? (
            <LiveWidgetBody entry={entry} unavailable={wallMode} />
          ) : entry.type === 'plugin' ? (
            <PluginWidgetBody entry={entry} unavailable={wallMode} />
          ) : (
            <TextWidgetBody entry={entry} titleShown={heading !== null} />
          )}
        </div>
        {editMode && (
          <button
            ref={resizeHandle.setNodeRef}
            {...resizeHandle.listeners}
            type="button"
            data-resize-handle=""
            aria-label={t('frame.resizeAriaLabel')}
            className="absolute -bottom-1.5 -right-1.5 size-11 cursor-nwse-resize touch-none rounded-2xl text-muted-foreground hover:text-foreground focus:outline-none focus-visible:ring-2 focus-visible:ring-ring"
          >
            {/* Follows the card's rounded corner, centred on its border. */}
            <svg viewBox="0 0 44 44" className="size-full" fill="none" aria-hidden>
              <path
                d="M38 15V20A18 18 0 0 1 20 38H15"
                stroke="currentColor"
                strokeWidth="5"
                strokeLinecap="round"
              />
            </svg>
          </button>
        )}
      </section>
      <WidgetConfigDialog
        dashboardId={dashboardId}
        entry={entry}
        open={configOpen}
        onOpenChange={setConfigOpen}
        onPatched={onPatched}
      />
    </>
  )
}
