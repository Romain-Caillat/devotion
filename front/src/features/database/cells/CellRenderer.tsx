import type { Property, PropertyType } from '@/lib/types'
import { TextCell } from './TextCell'
import { NumberCell } from './NumberCell'
import { DateCell } from './DateCell'
import { BooleanCell } from './BooleanCell'
import { PlaceholderCell } from './PlaceholderCell'

interface CellRendererProps {
  property: Property
  value: unknown
  /** Emits the new value (type-canonical for the cell kind) or `null`
   *  to signal "clear this cell". */
  onCommit: (next: unknown) => void
  /** Used in both TableView and the full-page Properties Header — the
   *  label name includes the entry title when known so screen readers
   *  announce which row a cell belongs to. */
  ariaLabel: string
  /** Start in edit mode (InlineNewRow sets this for the Title and
   *  first-focused cell). */
  alwaysEditing?: boolean
}

/**
 * Dispatches to the correct cell editor for a given property type. One
 * component covers both the Table view's inline editing and the full-page
 * Properties Header — same component, same behavior, same tests.
 *
 * Types whose full editor is deferred (Select / Multi-select / Relation /
 * File) render a `PlaceholderCell` that displays the value read-only with
 * a tooltip pointing at the future story.
 */
export function CellRenderer({
  property,
  value,
  onCommit,
  ariaLabel,
  alwaysEditing,
}: CellRendererProps) {
  const t: PropertyType = property.type
  switch (t) {
    case 'text':
      return (
        <TextCell
          value={value}
          onCommit={onCommit}
          ariaLabel={ariaLabel}
          alwaysEditing={alwaysEditing}
        />
      )
    case 'number':
      return (
        <NumberCell
          value={value}
          onCommit={onCommit}
          ariaLabel={ariaLabel}
          alwaysEditing={alwaysEditing}
        />
      )
    case 'date':
      return (
        <DateCell
          value={value}
          onCommit={onCommit}
          ariaLabel={ariaLabel}
          alwaysEditing={alwaysEditing}
        />
      )
    case 'boolean':
      return (
        <BooleanCell value={value} onCommit={onCommit} ariaLabel={ariaLabel} />
      )
    default:
      return <PlaceholderCell propertyType={t} value={value} ariaLabel={ariaLabel} />
  }
}
