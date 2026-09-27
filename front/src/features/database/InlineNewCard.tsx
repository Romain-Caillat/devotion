import { useEffect, useRef, useState } from 'react'
import { useTranslation } from 'react-i18next'

interface InlineNewCardProps {
  onCommit: (title: string) => Promise<void>
  onCancel: () => void
  /** Latest error from the server, surfaced inline. */
  error: string | null
}

/**
 * Story 2.5 — inline card creator at the bottom of a Kanban column.
 * Mirrors `InlineNewRow` from Story 2.3 in UX: focus on mount,
 * Enter commits, Escape cancels. The column value is pre-filled by
 * the parent's `onCommit` closure.
 */
export function InlineNewCard({ onCommit, onCancel, error }: InlineNewCardProps) {
  const { t } = useTranslation(['databaseLayouts', 'common'])
  const [draft, setDraft] = useState('')
  const [submitting, setSubmitting] = useState(false)
  const inputRef = useRef<HTMLInputElement>(null)
  // Backstop in case the parent unmounts the card mid-submit.
  const submittingRef = useRef(false)

  useEffect(() => {
    requestAnimationFrame(() => inputRef.current?.focus())
  }, [])

  const submit = async () => {
    if (submittingRef.current) return
    const trimmed = draft.trim()
    if (!trimmed) return
    submittingRef.current = true
    setSubmitting(true)
    try {
      await onCommit(trimmed)
    } finally {
      submittingRef.current = false
      setSubmitting(false)
    }
  }

  return (
    <li className="list-none">
      <div className="flex flex-col gap-1 rounded border border-dashed border-border bg-background px-2 py-1.5">
        <input
          ref={inputRef}
          type="text"
          className="w-full rounded border border-input bg-background px-2 py-1 text-sm focus:outline-none focus:ring-2 focus:ring-ring disabled:opacity-60"
          value={draft}
          placeholder={t('inlineNewCard.placeholder')}
          aria-label={t('inlineNewCard.placeholder')}
          aria-busy={submitting}
          disabled={submitting}
          onChange={(e) => setDraft(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === 'Enter') {
              e.preventDefault()
              void submit()
            } else if (e.key === 'Escape') {
              e.preventDefault()
              onCancel()
            }
          }}
        />
        {error && (
          <p className="text-[11px] text-destructive" role="alert">
            {error}
          </p>
        )}
      </div>
    </li>
  )
}
