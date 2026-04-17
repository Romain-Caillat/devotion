import { useEffect, useRef, useState } from 'react'

interface NumberCellProps {
  value: unknown
  onCommit: (next: number | null) => void
  ariaLabel: string
  alwaysEditing?: boolean
}

/**
 * Number cell — `<input type="number">` with blur / Enter commit.
 *
 * Commits a finite number or `null` on empty input. Non-finite values
 * (NaN / Infinity from a paste) are silently discarded client-side; the
 * backend also rejects them (see `PropertyType::validate_value` for
 * `Number`), so a bad value can't leak through either layer.
 */
export function NumberCell({ value, onCommit, ariaLabel, alwaysEditing }: NumberCellProps) {
  const displayValue = typeof value === 'number' && Number.isFinite(value) ? value : null
  const [editing, setEditing] = useState(alwaysEditing ?? false)
  const [draft, setDraft] = useState<string>(displayValue != null ? String(displayValue) : '')
  const inputRef = useRef<HTMLInputElement>(null)

  useEffect(() => {
    if (editing) {
      setDraft(displayValue != null ? String(displayValue) : '')
      requestAnimationFrame(() => inputRef.current?.focus())
    }
  }, [editing, displayValue])

  const commit = () => {
    const trimmed = draft.trim()
    if (trimmed === '') {
      if (displayValue !== null) onCommit(null)
      if (!alwaysEditing) setEditing(false)
      return
    }
    const parsed = Number(trimmed)
    if (!Number.isFinite(parsed)) {
      // Refuse silently; leave the draft in place so the user can fix it.
      return
    }
    if (parsed !== displayValue) onCommit(parsed)
    if (!alwaysEditing) setEditing(false)
  }

  const cancel = () => {
    setDraft(displayValue != null ? String(displayValue) : '')
    if (!alwaysEditing) setEditing(false)
  }

  if (!editing) {
    return (
      <button
        type="button"
        className="w-full truncate px-2 py-1 text-right text-sm tabular-nums hover:bg-muted focus:outline-none focus:ring-2 focus:ring-ring"
        aria-label={ariaLabel}
        onClick={() => setEditing(true)}
      >
        {displayValue != null ? (
          displayValue.toLocaleString()
        ) : (
          <span className="text-muted-foreground">—</span>
        )}
      </button>
    )
  }

  return (
    <input
      ref={inputRef}
      type="number"
      inputMode="decimal"
      className="w-full rounded border border-input bg-background px-2 py-1 text-right text-sm tabular-nums focus:outline-none focus:ring-2 focus:ring-ring"
      value={draft}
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
