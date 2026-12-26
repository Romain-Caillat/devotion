import { useDraggable } from '@dnd-kit/core'
import { CSS } from '@dnd-kit/utilities'
import { useNavigate } from 'react-router'
import { useTranslation } from 'react-i18next'
import { useEntryPath } from '@/lib/entryPath'
import type { Block, Property } from '@/lib/types'
import { blockTitle } from '@/lib/utils'
import { CellRenderer } from './cells'
import { pickPreviews } from './cardPreviews'
import { EntryMenu } from './EntryMenu'
import type { EntryActions } from './useEntryActions'
import { PendingMark } from '@/features/offline/PendingMark'

interface KanbanCardProps {
  entry: Block
  schema: Property[]
  groupProperty: Property
  /** Entry menu; none when omitted (e.g. the drag overlay copy). */
  actions?: EntryActions
}

/**
 * Ends the drag in progress. The pointer sensors cancel on Escape
 * (dnd-kit listens for it on the document while a drag is pending or
 * active); there is no other way to cancel from outside.
 */
function cancelDrag() {
  document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', code: 'Escape' }))
}

/**
 * Story 2.5 — one card in a Kanban column. Pure-presentational dragger.
 *
 * Preview rule (AC6): title + up to 3 non-group non-empty non-disabled
 * property values, each rendered as a terse key/value pair. The
 * disabled type (api-embed) and the group property itself are skipped. The title cell is always shown separately above the previews.
 *
 * `platform/unify-item-menus` — the card carries the entry menu. With a
 * mouse there is no clash: a drag starts after 5px of movement, the
 * menu on a right-click. With a finger the card lifts after 250ms and
 * the menu comes at 500ms, unless the finger moved by then (Base UI
 * cancels its hold past 10px). So a hold that stays still ends in the
 * menu, and the lifted card is put back; a hold that moves is a drag.
 */
export function KanbanCard({ entry, schema, groupProperty, actions }: KanbanCardProps) {
  const { t } = useTranslation(['databaseLayouts', 'common'])
  const navigate = useNavigate()
  const entryPath = useEntryPath()
  const { attributes, listeners, setNodeRef, transform, isDragging } = useDraggable({
    id: entry.id,
    data: { entryId: entry.id },
  })

  const title = blockTitle(entry, t('common:untitled'))
  const previews = pickPreviews(entry, schema, { excludeProperty: groupProperty })

  const style: React.CSSProperties = {
    transform: CSS.Translate.toString(transform),
    opacity: isDragging ? 0.4 : 1,
  }

  return (
    <li ref={setNodeRef} style={style} className="list-none">
      <EntryMenu
        entry={entry}
        {...actions}
        // An optimistic placeholder has no block on the server yet.
        disabled={!actions || entry.id.startsWith('tmp-')}
        onOpenChange={(open) => {
          if (open && isDragging) cancelDrag()
        }}
        render={
          <button
            type="button"
            {...attributes}
            {...listeners}
            className="flex w-full flex-col gap-1 rounded border border-border bg-background px-2 py-1.5 text-left text-sm shadow-sm select-none [-webkit-touch-callout:none] transition-colors hover:bg-muted hover:border-foreground/20 focus:outline-none focus:ring-2 focus:ring-ring"
            aria-label={t('kanban.cardLabel', { title })}
            onClick={(e) => {
              // Avoid navigation when the click was actually the end of a
              // drag gesture — dnd-kit's activation constraint keeps small
              // movements as clicks, so this branch only fires on genuine
              // clicks.
              if (e.defaultPrevented) return
              navigate(entryPath(entry.id))
            }}
          >
            <span className="font-medium text-foreground">
              {title}
              <PendingMark id={entry.id} />
            </span>
            {previews.length > 0 && (
              <dl className="grid grid-cols-[auto_1fr] gap-x-2 text-xs text-muted-foreground">
                {previews.map(({ property, value }) => (
                  <div key={property.name} className="contents">
                    <dt className="truncate">{property.name}</dt>
                    <dd className="truncate">
                      <CellRenderer
                        property={property}
                        value={value}
                        onCommit={NOOP}
                        ariaLabel={t('shared.previewLabel', { name: property.name })}
                        variant="card"
                      />
                    </dd>
                  </div>
                ))}
              </dl>
            )}
          </button>
        }
      />
    </li>
  )
}

const NOOP = () => {}
