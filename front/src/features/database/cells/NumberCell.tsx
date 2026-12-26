import { useEffect, useRef, useState } from 'react'
import { useTranslation } from 'react-i18next'
import { formatNumber } from '@/lib/format'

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
 * `Number`), so a bad value can't leak through either layer. Text the
 * browser cannot read as a number arrives as `''`: it is refused, never
 * taken for a cleared cell.
 */
export function NumberCell({ value, onCommit, ariaLabel, alwaysEditing }: NumberCellProps) {
  // `t`, and a re-render on a language switch (number format).
  const { t } = useTranslation('database')
  const displayValue = typeof value === 'number' && Number.isFinite(value) ? value : null
  const [editing, setEditing] = useState(alwaysEditing ?? false)
  const [draft, setDraft] = useState<string>(displayValue != null ? String(displayValue) : '')
  const [unreadable, setUnreadable] = useState(false)
  const inputRef = useRef<HTMLInputElement>(null)
  const userInitiatedEdit = useRef(false)

  useEffect(() => {
    if (editing && !alwaysEditing) {
      setDraft(displayValue != null ? String(displayValue) : '')
    }
  }, [editing, displayValue, alwaysEditing])

  useEffect(() => {
    if (editing && userInitiatedEdit.current) {
      requestAnimationFrame(() => inputRef.current?.focus())
    }
  }, [editing])

  const commit = () => {
    if (inputRef.current?.validity.badInput) {
      setUnreadable(true)
      return
    }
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
    setUnreadable(false)
    // The unreadable text is not in `draft`: clear it from the field too.
    if (inputRef.current?.validity.badInput) inputRef.current.value = ''
    setDraft(displayValue != null ? String(displayValue) : '')
    if (!alwaysEditing) setEditing(false)
  }

  if (!editing) {
    return (
      <button
        type="button"
        className="w-full truncate px-3 py-1.5 text-right text-sm tabular-nums hover:bg-muted focus:outline-none focus:ring-2 focus:ring-ring focus:ring-inset"
        aria-label={ariaLabel}
        onClick={() => {
          userInitiatedEdit.current = true
          setEditing(true)
        }}
      >
        {displayValue != null ? (
          formatNumber(displayValue)
        ) : (
          <span className="text-muted-foreground">—</span>
        )}
      </button>
    )
  }

  const input = (
    <input
      ref={inputRef}
      type="number"
      inputMode="decimal"
      placeholder={alwaysEditing ? '—' : undefined}
      className="w-full bg-transparent px-3 py-1.5 text-right text-sm tabular-nums [appearance:textfield] [&::-webkit-inner-spin-button]:appearance-none [&::-webkit-outer-spin-button]:appearance-none placeholder:text-muted-foreground/60 hover:bg-muted/40 focus:outline-none focus:bg-background focus:ring-2 focus:ring-ring focus:ring-inset"
      value={draft}
      aria-label={ariaLabel}
      aria-invalid={unreadable || undefined}
      onInput={() => setUnreadable(false)}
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
  return (
    <div className="w-full">
      {input}
      {unreadable && (
        <p role="alert" className="px-3 pb-1 text-right text-xs text-destructive">
          {t('cells.number.unreadable')}
        </p>
      )}
    </div>
  )
}
