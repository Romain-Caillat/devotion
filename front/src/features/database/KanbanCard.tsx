import { useDraggable } from '@dnd-kit/core'
import { CSS } from '@dnd-kit/utilities'
import { useNavigate } from 'react-router'
import type { Block, Property } from '@/lib/types'
import { blockTitle } from '@/lib/utils'
import { CellRenderer } from './cells'

interface KanbanCardProps {
  entry: Block
  schema: Property[]
  groupProperty: Property
}

/**
 * Story 2.5 — one card in a Kanban column. Pure-presentational dragger.
 *
 * Preview rule (AC6): title + up to 3 non-group non-empty non-disabled
 * property values, each rendered as a terse key/value pair. Disabled
 * types (formula/rollup/api-embed) and the group property itself are
 * skipped. The title cell is always shown separately above the previews.
 */
export function KanbanCard({ entry, schema, groupProperty }: KanbanCardProps) {
  const navigate = useNavigate()
  const { attributes, listeners, setNodeRef, transform, isDragging } = useDraggable({
    id: entry.id,
    data: { entryId: entry.id },
  })

  const title = blockTitle(entry, 'Untitled')
  const previews = pickPreviews(entry, schema, groupProperty, 3)

  const style: React.CSSProperties = {
    transform: CSS.Translate.toString(transform),
    opacity: isDragging ? 0.4 : 1,
  }

  return (
    <li ref={setNodeRef} style={style} className="list-none">
      <button
        type="button"
        {...attributes}
        {...listeners}
        className="flex w-full flex-col gap-1 rounded border border-border bg-background px-2 py-1.5 text-left text-sm shadow-sm transition-colors hover:bg-muted hover:border-foreground/20 focus:outline-none focus:ring-2 focus:ring-ring"
        aria-label={`${title} — drag to move column`}
        onClick={(e) => {
          // Avoid navigation when the click was actually the end of a
          // drag gesture — dnd-kit's activation constraint keeps small
          // movements as clicks, so this branch only fires on genuine
          // clicks.
          if (e.defaultPrevented) return
          navigate(`/page/${entry.id}`)
        }}
      >
        <span className="font-medium text-foreground">{title}</span>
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
                    ariaLabel={`${property.name}: preview`}
                    variant="card"
                  />
                </dd>
              </div>
            ))}
          </dl>
        )}
      </button>
    </li>
  )
}

const NOOP = () => {}

interface Preview {
  property: Property
  value: unknown
}

function pickPreviews(
  entry: Block,
  schema: Property[],
  groupProperty: Property,
  cap: number,
): Preview[] {
  const values = entry.properties.values
  const valuesMap =
    typeof values === 'object' && values !== null
      ? (values as Record<string, unknown>)
      : {}
  const out: Preview[] = []
  for (const property of schema) {
    if (out.length >= cap) break
    if (property.name.toLowerCase() === 'title') continue
    if (property.name === groupProperty.name) continue
    if (
      property.type === 'formula' ||
      property.type === 'rollup' ||
      property.type === 'api-embed'
    )
      continue
    const value = valuesMap[property.name]
    if (value == null || value === '') continue
    out.push({ property, value })
  }
  return out
}
