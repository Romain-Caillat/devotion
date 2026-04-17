import { useEffect, useState } from 'react'
import type { Property } from '@/lib/types'
import { CellRenderer } from './cells'
import { InlineTitleInput } from './TitleCell'

interface InlineNewRowProps {
  schema: Property[]
  /** Called when the user presses Enter from any cell. Emits `{title,
   *  values}` with empty / unset fields normalized away. */
  onCommit: (draft: { title?: string; values?: Record<string, unknown> }) => void
  onCancel: () => void
  /** When the caller wants to display a row-level error below the row
   *  (e.g. backend validation failure that couldn't be mapped to a
   *  single cell). */
  error?: string | null
}

/**
 * Inline new-row editor — AC1 / AC2 of Story 2.3.
 *
 * Layout: one cell per schema property. The first cell (Title) is a
 * plain text input wired to `titleDraft`; every subsequent cell goes
 * through the `CellRenderer` dispatcher bound to the `valuesDraft`.
 *
 * Commit triggers:
 *   - Enter from any cell → `onCommit` with the current draft.
 *   - Escape from any cell or Cancel button → `onCancel`.
 *
 * Title is NEVER stuffed into `values` — see Story 2.3 §Data Model.
 */
export function InlineNewRow({
  schema,
  onCommit,
  onCancel,
  error,
}: InlineNewRowProps) {
  const [titleDraft, setTitleDraft] = useState('')
  const [valuesDraft, setValuesDraft] = useState<Record<string, unknown>>({})

  // Reset state whenever the row is re-opened (the parent keys us on
  // a counter or unmounts between sessions, but belt-and-braces).
  useEffect(() => {
    setTitleDraft('')
    setValuesDraft({})
  }, [])

  const commit = () => {
    const pruned = pruneEmpty(valuesDraft)
    onCommit({
      title: titleDraft.trim() || undefined,
      values: Object.keys(pruned).length > 0 ? pruned : undefined,
    })
  }

  const handleCellCommit = (propName: string, value: unknown) => {
    setValuesDraft((prev) => {
      if (value === null || value === undefined || value === '') {
        const { [propName]: _dropped, ...rest } = prev
        void _dropped
        return rest
      }
      return { ...prev, [propName]: value }
    })
  }

  return (
    <tr
      className="border-t border-border bg-muted/20"
      onKeyDown={(e) => {
        // Enter bubbles up from inputs — this catches cases where a cell
        // did not handle Enter itself (e.g. the Date popover trigger
        // when nothing is selected yet).
        if (e.key === 'Enter' && !e.defaultPrevented) {
          e.preventDefault()
          commit()
        } else if (e.key === 'Escape' && !e.defaultPrevented) {
          e.preventDefault()
          onCancel()
        }
      }}
    >
      {schema.map((property, idx) => (
        <td key={property.name} className="p-0 align-middle">
          {idx === 0 ? (
            <InlineTitleInput
              value={titleDraft}
              onChange={setTitleDraft}
              onEnter={commit}
              onEscape={onCancel}
              ariaLabel="Title for new entry"
              autoFocus
            />
          ) : (
            <CellRenderer
              property={property}
              value={valuesDraft[property.name]}
              onCommit={(v) => handleCellCommit(property.name, v)}
              ariaLabel={`${property.name} for new entry`}
              alwaysEditing
            />
          )}
        </td>
      ))}
      {error && (
        <td colSpan={schema.length} className="px-2 py-1 text-xs text-destructive">
          {error}
        </td>
      )}
    </tr>
  )
}

function pruneEmpty(draft: Record<string, unknown>): Record<string, unknown> {
  const out: Record<string, unknown> = {}
  for (const [key, value] of Object.entries(draft)) {
    if (value === null || value === undefined || value === '') continue
    if (Array.isArray(value) && value.length === 0) continue
    out[key] = value
  }
  return out
}
