import { useEffect, useRef, useState } from 'react'

interface TextCellProps {
  value: unknown
  onCommit: (next: string | null) => void
  ariaLabel: string
  /** When true, the cell starts in edit mode with the input focused
   *  (used by InlineNewRow so the user can type immediately). */
  alwaysEditing?: boolean
}

/**
 * Text cell — click-to-edit with blur / Enter commit, Escape cancel.
 *
 * Commits the trimmed value; sends `null` to the parent when the input
 * is cleared (the parent forwards `null` to the backend, which interprets
 * it as "delete this cell's value" on the update path or drops it on the
 * create path — see Story 2.3 Data Model §Null is delete).
 */
export function TextCell({ value, onCommit, ariaLabel, alwaysEditing }: TextCellProps) {
  const displayValue = typeof value === 'string' ? value : ''
  const [editing, setEditing] = useState(alwaysEditing ?? false)
  const [draft, setDraft] = useState(displayValue)
  const inputRef = useRef<HTMLInputElement>(null)

  useEffect(() => {
    if (editing) {
      setDraft(displayValue)
      // Focus on edit-mode entry; `autoFocus` would race under React 19
      // StrictMode double-invoke.
      requestAnimationFrame(() => inputRef.current?.focus())
    }
  }, [editing, displayValue])

  const commit = () => {
    const trimmed = draft.trim()
    if (trimmed === displayValue) {
      if (!alwaysEditing) setEditing(false)
      return
    }
    onCommit(trimmed === '' ? null : trimmed)
    if (!alwaysEditing) setEditing(false)
  }

  const cancel = () => {
    setDraft(displayValue)
    if (!alwaysEditing) setEditing(false)
  }

  if (!editing) {
    return (
      <button
        type="button"
        className="w-full truncate px-2 py-1 text-left text-sm hover:bg-muted focus:outline-none focus:ring-2 focus:ring-ring"
        aria-label={ariaLabel}
        onClick={() => setEditing(true)}
      >
        {displayValue || <span className="text-muted-foreground">—</span>}
      </button>
    )
  }

  return (
    <input
      ref={inputRef}
      type="text"
      className="w-full rounded border border-input bg-background px-2 py-1 text-sm focus:outline-none focus:ring-2 focus:ring-ring"
      value={draft}
      maxLength={10_000}
      aria-label={ariaLabel}
      onChange={(e) => setDraft(e.target.value)}
      onKeyDown={(e) => {
        if (e.key === 'Enter') {
          e.preventDefault()
          commit()
        } else if (e.key === 'Escape') {
          e.preventDefault()
          cancel()
        }
      }}
      onBlur={commit}
    />
  )
}
