import type { PropertyType } from '@/lib/types'

interface PlaceholderCellProps {
  propertyType: PropertyType
  value: unknown
  ariaLabel: string
}

/**
 * Read-only cell for property types whose full editor is deferred to a
 * later story. Shows the raw value as plain text with a tooltip
 * explaining where the editor will ship.
 *
 * Scope boundaries (Story 2.3 §Scope Boundaries):
 *   - Select → Story 2.5 (Kanban introduces the option list UI)
 *   - Relation → Story 2.10 (RelationCell ships)
 *   - Multi-select → follow-up polish
 *   - File → follow-up polish (layered on files.ts upload pipeline)
 */
const FUTURE_EDITOR: Record<PropertyType, string | null> = {
  text: null,
  number: null,
  date: null,
  boolean: null,
  // Story 2.5: `select` is no longer a placeholder — SelectCell ships.
  // Kept in the map for exhaustiveness but the CellRenderer dispatch
  // never falls here anymore for Select properties.
  select: null,
  'multi-select': 'a follow-up story',
  // Story 2.10: `relation` is no longer a placeholder — RelationCell ships.
  // Kept in the map for exhaustiveness; CellRenderer never falls here
  // for Relation properties UNLESS the schema is malformed (target id
  // missing) — defensive fallback in CellRenderer's relation branch.
  relation: null,
  file: 'a follow-up story',
  // compute-columns: formula / rollup render through ComputedCell.
  formula: null,
  rollup: null,
  'api-embed': 'a later story',
}

export function PlaceholderCell({
  propertyType,
  value,
  ariaLabel,
}: PlaceholderCellProps) {
  const target = FUTURE_EDITOR[propertyType] ?? 'a later story'
  const display = formatValue(value)
  return (
    <div
      className="w-full truncate px-2 py-1 text-sm text-muted-foreground"
      aria-label={ariaLabel}
      title={`Full ${propertyType} editor coming in ${target}`}
    >
      {display}
    </div>
  )
}

function formatValue(value: unknown): React.ReactNode {
  if (value == null) return <span>—</span>
  if (typeof value === 'string') return value
  if (Array.isArray(value)) return value.join(', ')
  if (typeof value === 'object') return JSON.stringify(value)
  return String(value)
}
