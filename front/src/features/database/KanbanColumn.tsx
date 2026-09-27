import { useDroppable } from '@dnd-kit/core'
import type { Block, Property, SelectOption } from '@/lib/types'
import { OPTION_COLOR_CLASSES, ORPHAN_CHIP_CLASSES } from './optionColors'
import { KanbanCard } from './KanbanCard'
import type { EntryActions } from './useEntryActions'

interface KanbanColumnProps {
  /** `null` for the synthetic "(no value)" column. */
  option: SelectOption | null
  /** Display label — `option.name` for real columns, "(no value)" or
   *  "(orphan: X)" for synthetic ones. */
  label: string
  entries: Block[]
  schema: Property[]
  groupProperty: Property
  onAddEntry: () => void
  orphan?: boolean
  isInlineNewOpen?: boolean
  inlineNewSlot?: React.ReactNode
  /** `platform/adapt-mobile-layout` — phone board: the column takes most
   *  of the screen width and snaps into place when the board is swiped. */
  mobile?: boolean
  /** Entry menu on each card; none when omitted. */
  entryActions?: EntryActions
}

/** Drop-target id of a column; the phone column tabs reuse it as their list key. */
export function kanbanColumnKey(
  option: SelectOption | null,
  label: string,
  orphan?: boolean,
): string {
  return orphan ? `col-orphan-static-${label}` : option ? `col-${option.id}` : 'col-empty'
}

export function KanbanColumn({
  option,
  label,
  entries,
  schema,
  groupProperty,
  onAddEntry,
  orphan,
  isInlineNewOpen,
  inlineNewSlot,
  mobile = false,
  entryActions,
}: KanbanColumnProps) {
  // Story 2.5 — orphan columns are visual-only; they MUST NOT register
  // a drop target. Dropping a card on an orphan would either no-op
  // (current code, surprising visual feedback) or rebind to an
  // out-of-schema value (data corruption). The user's path to recover
  // an orphan entry is to open the card and re-pick a real option.
  const droppableId = kanbanColumnKey(option, label, orphan)
  const droppable = useDroppable({
    id: droppableId,
    data: { columnValue: option?.name ?? null, orphan: !!orphan },
    disabled: !!orphan,
  })
  const setNodeRef = orphan ? undefined : droppable.setNodeRef
  const isOver = orphan ? false : droppable.isOver

  const headingId = `kanban-column-${droppableId}-heading`
  const colorClass = orphan
    ? ORPHAN_CHIP_CLASSES
    : option?.color
      ? OPTION_COLOR_CLASSES[option.color]
      : OPTION_COLOR_CLASSES.gray

  return (
    <section
      aria-labelledby={headingId}
      data-kanban-column
      className={`flex flex-col gap-2 rounded-md border border-border bg-muted/20 p-2 ${
        mobile ? 'w-[85%] shrink-0 snap-start' : 'min-w-[260px] max-w-[320px]'
      } ${
        isOver ? 'ring-2 ring-ring' : ''
      }`}
    >
      <div className="flex items-center gap-2">
        <span
          id={headingId}
          className={`inline-flex items-center rounded px-1.5 py-0.5 text-xs font-medium ${colorClass}`}
        >
          {label}
        </span>
        <span className="text-xs text-muted-foreground">· {entries.length}</span>
        {!orphan && (
          <button
            type="button"
            className="ml-auto rounded px-1.5 py-0.5 text-xs text-muted-foreground pointer-coarse:min-h-11 pointer-coarse:min-w-11 hover:bg-muted hover:text-foreground focus:outline-none focus:ring-2 focus:ring-ring"
            aria-label={`Create entry in ${label}`}
            onClick={onAddEntry}
          >
            + New
          </button>
        )}
      </div>
      <ol
        ref={setNodeRef}
        role="list"
        className="flex min-h-[48px] flex-col gap-1.5"
      >
        {entries.map((entry) => (
          <KanbanCard
            key={entry.id}
            entry={entry}
            schema={schema}
            groupProperty={groupProperty}
            actions={entryActions}
          />
        ))}
        {isInlineNewOpen && inlineNewSlot}
      </ol>
    </section>
  )
}
