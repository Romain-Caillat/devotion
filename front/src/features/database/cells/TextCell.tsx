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
  // Track whether the user toggled edit mode interactively (vs. the
  // cell mounting in `alwaysEditing`). Only auto-focus on the user
  // gesture — InlineNewRow has many alwaysEditing cells and the last
  // to mount would otherwise steal focus from the Title input.
  const userInitiatedEdit = useRef(false)

  useEffect(() => {
    if (editing && !alwaysEditing) {
      setDraft(displayValue)
    }
  }, [editing, displayValue, alwaysEditing])

  useEffect(() => {
    if (editing && userInitiatedEdit.current) {
      requestAnimationFrame(() => inputRef.current?.focus())
    }
  }, [editing])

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
        className="w-full truncate px-3 py-1.5 text-left text-sm hover:bg-muted focus:outline-none focus:ring-2 focus:ring-ring focus:ring-inset"
        aria-label={ariaLabel}
        onClick={() => {
          userInitiatedEdit.current = true
          setEditing(true)
        }}
      >
        {displayValue || <span className="text-muted-foreground">—</span>}
      </button>
    )
  }

  return (
    <input
      ref={inputRef}
      type="text"
      placeholder={alwaysEditing ? '—' : undefined}
      className="w-full bg-transparent px-3 py-1.5 text-sm placeholder:text-muted-foreground/60 hover:bg-muted/40 focus:outline-none focus:bg-background focus:ring-2 focus:ring-ring focus:ring-inset"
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
