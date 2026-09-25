import type { Block, Property, PropertyType } from '@/lib/types'
import { TextCell } from './TextCell'
import { NumberCell } from './NumberCell'
import { DateCell } from './DateCell'
import { BooleanCell } from './BooleanCell'
import { PlaceholderCell } from './PlaceholderCell'
import { SelectCell } from './SelectCell'
import { RelationCell } from './RelationCell'
import { ComputedCell, formatComputed } from './ComputedCell'
import { computedError, isComputedType } from '@/lib/types'
import { Link2 } from 'lucide-react'
import { OPTION_COLOR_CLASSES } from '../optionColors'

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
  /** Story 2.5: compact rendering inside KanbanCard previews — terser
   *  formatting (relative dates, smaller chips, boolean as filled
   *  circle). When omitted (`undefined`), preserves Story 2.3 / 2.4
   *  Table behaviour exactly. Read-only — `onCommit` is never invoked
   *  in card mode (callers can pass a no-op). */
  variant?: 'card'
  /** Story 2.10 — pre-resolved Relation target (looked up via batched
   *  `blocksByIds` in the parent view). `null` = id is unresolvable;
   *  `undefined` = batched fetch in flight. Only Relation cells consume
   *  this; other types ignore it. */
  resolvedRelationTarget?: Block | null
  /** Story 2.10 — source entry id, passed to the RelationCell as the
   *  self-relation guard's exclude-id. */
  sourceEntryId?: string
  /** Story 2.10 — source collection id, used by RelationCell to detect
   *  the self-relation case. */
  sourceCollectionId?: string
}

/**
 * Dispatches to the correct cell editor for a given property type. One
 * component covers both the Table view's inline editing and the full-page
 * Properties Header — same component, same behavior, same tests.
 *
 * Story 2.10 — Relation now ships a real editor (RelationCell). Multi-
 * select / File still fall through to PlaceholderCell.
 */
export function CellRenderer({
  property,
  value,
  onCommit,
  ariaLabel,
  alwaysEditing,
  variant,
  resolvedRelationTarget,
  sourceEntryId,
  sourceCollectionId,
}: CellRendererProps) {
  const t: PropertyType = property.type

  // Story 2.5 — card variant renders compact, read-only previews used
  // by KanbanCard. Per-type formatting differs (relative dates,
  // smaller select chips, boolean circle); the default Table path is
  // untouched.
  if (variant === 'card') {
    return <CardPreviewCell property={property} value={value} ariaLabel={ariaLabel} />
  }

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
    case 'select':
      return (
        <SelectCell
          property={property}
          value={value}
          onCommit={onCommit}
          ariaLabel={ariaLabel}
          alwaysEditing={alwaysEditing}
        />
      )
    case 'relation':
      // Story 2.10 — Relation property without a `targetCollectionId` in
      // its schema entry is a malformed schema (the validator rejects
      // such properties at creation time). Defensively fall back to
      // PlaceholderCell so the row still renders rather than crashing.
      if (!property.targetCollectionId || !sourceEntryId || !sourceCollectionId) {
        return (
          <PlaceholderCell propertyType={t} value={value} ariaLabel={ariaLabel} />
        )
      }
      return (
        <RelationCell
          property={property}
          value={value}
          resolvedTarget={resolvedRelationTarget}
          sourceEntryId={sourceEntryId}
          sourceCollectionId={sourceCollectionId}
          onCommit={onCommit as (next: string | null) => void}
          ariaLabel={ariaLabel}
          alwaysEditing={alwaysEditing}
        />
      )
    case 'formula':
    case 'rollup':
      // compute-columns — server-computed, read-only everywhere
      // (Table, entry header, inline new row, filter operands excluded).
      return <ComputedCell value={value} ariaLabel={ariaLabel} />
    default:
      return <PlaceholderCell propertyType={t} value={value} ariaLabel={ariaLabel} />
  }
}

interface CardPreviewCellProps {
  property: Property
  value: unknown
  ariaLabel: string
}

/**
 * Compact read-only preview used inside KanbanCard previews (AC6).
 *
 * - Date → relative ("2 days ago", "in 3 hours") via `Intl.RelativeTimeFormat`.
 * - Boolean → filled / empty circle (no text).
 * - Select → small colour-tinted chip via `OPTION_COLOR_CLASSES`.
 * - Number → right-aligned tabular figure.
 * - Text / others → plain truncated string.
 *
 * Never invokes any handler; never renders an editor. JSON.stringify is
 * never used — unknown shapes render as the empty string so a malformed
 * cell can't leak raw JSON to the user.
 */
function CardPreviewCell({ property, value, ariaLabel }: CardPreviewCellProps) {
  if (value == null || value === '') return <span aria-label={ariaLabel} />
  const t = property.type
  if (isComputedType(t)) {
    if (computedError(value)) return <span aria-label={ariaLabel} />
    return <span aria-label={ariaLabel}>{formatComputed(value)}</span>
  }
  if (t === 'boolean') {
    const checked = !!value
    return (
      <span
        aria-label={`${ariaLabel}: ${checked ? 'true' : 'false'}`}
        className={
          checked
            ? 'inline-block h-2.5 w-2.5 rounded-full bg-foreground'
            : 'inline-block h-2.5 w-2.5 rounded-full border border-foreground'
        }
      />
    )
  }
  if (t === 'date' && typeof value === 'string') {
    const formatted = formatRelativeDate(value)
    return <span aria-label={ariaLabel}>{formatted}</span>
  }
  if (t === 'number') {
    return (
      <span aria-label={ariaLabel} className="text-right tabular-nums">
        {String(value)}
      </span>
    )
  }
  if (t === 'select' && typeof value === 'string') {
    const matching = property.options?.find(
      (o) => o.name.toLowerCase() === value.toLowerCase(),
    )
    const cls = matching?.color
      ? `inline-flex items-center rounded px-1.5 py-0.5 text-[11px] ${OPTION_COLOR_CLASSES[matching.color]}`
      : 'inline-flex items-center rounded px-1.5 py-0.5 text-[11px] bg-muted text-muted-foreground'
    return (
      <span aria-label={ariaLabel} className={cls}>
        {matching?.name ?? value}
      </span>
    )
  }
  if (t === 'relation' && typeof value === 'string' && value) {
    // Story 2.10 — card preview never resolves the target title (would
    // re-trigger the per-card lookup the batched cache closes only on
    // TableView). Compact icon + always-1 count keeps the card tight.
    return (
      <span
        aria-label={`${ariaLabel}: 1 link`}
        className="inline-flex items-center gap-0.5 rounded bg-muted px-1.5 py-0.5 text-[11px] text-muted-foreground"
      >
        <Link2 size={10} aria-hidden="true" /> 1
      </span>
    )
  }
  if (typeof value === 'string') return <span aria-label={ariaLabel}>{value}</span>
  if (typeof value === 'number' || typeof value === 'boolean')
    return <span aria-label={ariaLabel}>{String(value)}</span>
  // Unknown shape (objects, arrays the schema doesn't expose) — render
  // empty rather than dump JSON.
  return <span aria-label={ariaLabel} />
}

const RELATIVE_TIME_FORMATTER = new Intl.RelativeTimeFormat(undefined, { numeric: 'auto' })

function formatRelativeDate(iso: string): string {
  const ts = Date.parse(iso)
  if (Number.isNaN(ts)) return iso
  const diffMs = ts - Date.now()
  const absMs = Math.abs(diffMs)
  const minute = 60_000
  const hour = 60 * minute
  const day = 24 * hour
  if (absMs < hour) {
    return RELATIVE_TIME_FORMATTER.format(Math.round(diffMs / minute), 'minute')
  }
  if (absMs < day) {
    return RELATIVE_TIME_FORMATTER.format(Math.round(diffMs / hour), 'hour')
  }
  if (absMs < 30 * day) {
    return RELATIVE_TIME_FORMATTER.format(Math.round(diffMs / day), 'day')
  }
  // Fall back to ISO date for distant timestamps so months / years look
  // unambiguous regardless of locale.
  return iso.slice(0, 10)
}
