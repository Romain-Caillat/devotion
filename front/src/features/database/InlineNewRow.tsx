import { useEffect, useRef, useState } from 'react'
import { useTranslation } from 'react-i18next'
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
  const { t } = useTranslation('database')
  const [titleDraft, setTitleDraft] = useState('')
  const [valuesDraft, setValuesDraft] = useState<Record<string, unknown>>({})

  // Refs mirror state so the row-level Enter handler reads the latest
  // values even when the cell that just committed used `preventDefault`
  // (TextCell, NumberCell, DateCell all do — their Enter triggers
  // their own onCommit which only updates the cell value, not the
  // row). Without the refs, the row's commit reads stale state and
  // sends an empty values map to the server.
  const titleDraftRef = useRef('')
  const valuesDraftRef = useRef<Record<string, unknown>>({})

  // Reset state whenever the row is re-opened (the parent keys us on
  // a counter or unmounts between sessions, but belt-and-braces).
  useEffect(() => {
    setTitleDraft('')
    setValuesDraft({})
    titleDraftRef.current = ''
    valuesDraftRef.current = {}
  }, [])

  const handleTitleChange = (v: string) => {
    titleDraftRef.current = v
    setTitleDraft(v)
  }

  // Guard against double-fire when Enter triggers both a cell-level
  // onEnter AND bubbles to the row. Reset on next tick so the inline
  // row can be re-used after a successful commit.
  const committingRef = useRef(false)

  const commit = () => {
    if (committingRef.current) return
    committingRef.current = true
    const pruned = pruneEmpty(valuesDraftRef.current)
    onCommit({
      title: titleDraftRef.current.trim() || undefined,
      values: Object.keys(pruned).length > 0 ? pruned : undefined,
    })
    // Release the guard on the next macrotask so a fresh keypress can
    // commit again (parent unmount/remount via key bump usually beats
    // us to it, but this is the safe fallback).
    setTimeout(() => {
      committingRef.current = false
    }, 0)
  }

  const handleCellCommit = (propName: string, value: unknown) => {
    const next = { ...valuesDraftRef.current }
    if (value === null || value === undefined || value === '') {
      delete next[propName]
    } else {
      next[propName] = value
    }
    valuesDraftRef.current = next
    setValuesDraft(next)
  }

  return (
    <tr
      className="border-t border-border bg-muted/20"
      onKeyDown={(e) => {
        // Enter from a data cell bubbles here AFTER the cell's own
        // handler has already run preventDefault + committed the cell
        // value into our ref. We commit the row regardless of
        // defaultPrevented — the cell's preventDefault is just
        // "stop the form-submit default", not a signal to skip us.
        if (e.key === 'Enter') {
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
              onChange={handleTitleChange}
              onEnter={commit}
              onEscape={onCancel}
              ariaLabel={t('table.newRowTitleAriaLabel')}
              autoFocus
            />
          ) : (
            // Non-title cells render in display mode so the user is
            // not dropped into edit mode on the LAST property when the
            // row spawns. Title gets autoFocus; users click any other
            // cell to fill it in. (Audit 2026-04-25, finding HIGH-3.)
            <CellRenderer
              property={property}
              value={valuesDraft[property.name]}
              onCommit={(v) => handleCellCommit(property.name, v)}
              ariaLabel={t('table.newRowCellAriaLabel', { property: property.name })}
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
