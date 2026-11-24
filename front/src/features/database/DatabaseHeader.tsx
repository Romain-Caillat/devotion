import type { ReactNode } from 'react'
import { useTranslation } from 'react-i18next'
import { AgentTouchMark } from '@/features/agents/AgentTouchMark'
import { VaultVersionMarker } from '@/features/offline/VaultVersionMarker'
import { ArrowUpRight } from 'lucide-react'
import type { Block, Property, ViewConfig } from '@/lib/types'
import { blockTitle } from '@/lib/utils'
import { DatabaseToolbar } from './DatabaseToolbar'
import { PropertyEditor } from './PropertyEditor'
import { useViewSource } from './viewSource'

interface DatabaseHeaderProps {
  collection: Block
  schema: Property[]
  config: ViewConfig
  onConfigChange: (next: ViewConfig) => void
  onCollectionUpdated: (updated: Block) => void
  /** Rendered inside a page instead of as the full page. */
  embedded: boolean
  viewTabs?: ReactNode
  /** `nest-in-pages` — the "open as full page" affordance. */
  titleAction?: ReactNode
  showColumns?: boolean
  /** See `DatabaseToolbar.extraControls`. */
  extraControls?: ReactNode
}

/**
 * Title row shared by the five database views: database title, view
 * tabs, Filter / Sort / Group / Columns, property editor and, when
 * embedded, "open as full page".
 *
 * Overflow rule: nothing in this row scrolls except the view-tab strip
 * (no visible scrollbar). Every level between the row and the tab list
 * carries `min-w-0` so the strip can shrink. The controls never shrink
 * or scroll: when the row is too narrow (a phone), the controls wrap
 * onto the next line instead. Popovers render in portals, so nothing
 * here needs to clip.
 */
export function DatabaseHeader({
  collection,
  schema,
  config,
  onConfigChange,
  onCollectionUpdated,
  embedded,
  viewTabs,
  titleAction,
  showColumns,
  extraControls,
}: DatabaseHeaderProps) {
  const { t } = useTranslation(['database', 'linkedViews', 'common'])
  // databases/embed-linked-views — a linked view shows its source's
  // title as a link to the source (never renamed from here), and hides
  // the controls its reader may not use: settings follow the host page,
  // columns follow the source.
  const { canEditConfig, canEditSchema, openSource, structureLocked } = useViewSource()
  const title = blockTitle(collection, t('common:untitledDatabase'))
  return (
    <div
      className={
        embedded
          ? 'mb-1 flex flex-wrap items-center justify-between gap-x-3 gap-y-1'
          : 'mb-4 flex flex-wrap items-center justify-between gap-3'
      }
    >
      <h1
        title={embedded ? title : undefined}
        className={
          embedded
            ? 'min-w-0 max-w-[40%] shrink-0 truncate text-sm font-medium text-foreground'
            : 'min-w-0 max-w-full break-words text-2xl font-semibold text-foreground'
        }
      >
        {openSource ? (
          <button
            type="button"
            onClick={openSource}
            aria-label={t('linkedViews:header.openSource', { title })}
            className="inline-flex max-w-full items-center gap-1 truncate rounded hover:underline"
          >
            <ArrowUpRight size={14} aria-hidden="true" className="shrink-0 text-muted-foreground" />
            <span className="truncate">{title}</span>
          </button>
        ) : (
          title
        )}
      </h1>
      {/* Embedded: revealed on hover or focus on desktop, always shown on
          touch. The "open as full page" affordance shares this cluster
          instead of being layered over it by the host node. */}
      <div
        data-testid="database-header-controls"
        className={
          embedded
            ? 'flex min-w-0 max-w-full flex-wrap items-center gap-2 opacity-0 pointer-coarse:opacity-100 transition-opacity focus-within:opacity-100 group-hover/db:opacity-100 group-focus-within/db:opacity-100'
            : 'flex min-w-0 max-w-full flex-wrap items-center gap-2'
        }
      >
        <VaultVersionMarker blockId={collection.id} />
        {!embedded && <AgentTouchMark blockId={collection.id} />}
        {titleAction && <div className="flex shrink-0 items-center">{titleAction}</div>}
        {canEditConfig || structureLocked?.config ? (
          <DatabaseToolbar
            schema={schema}
            config={config}
            onConfigChange={onConfigChange}
            viewTabs={viewTabs}
            showColumns={showColumns}
            extraControls={extraControls}
            disabled={structureLocked?.config}
            disabledReason={structureLocked?.reason}
          />
        ) : (
          viewTabs
        )}
        {(canEditSchema || structureLocked?.schema) && (
          <div className="shrink-0">
            <PropertyEditor
              collectionId={collection.id}
              existingSchema={schema}
              onPropertyAdded={onCollectionUpdated}
            />
          </div>
        )}
      </div>
    </div>
  )
}
