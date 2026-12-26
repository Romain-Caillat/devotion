import { useEffect, useRef, useState } from 'react'
import { useTranslation } from 'react-i18next'
import { apiErrorMessage } from '@/lib/errorMessages'

interface QuickAddInputProps {
  /** Called with the trimmed entry title; resolves when the call completes. */
  onCommit: (title: string) => Promise<void>
  /** Placeholder copy. Defaults to the translated "Add an entry…". */
  placeholder?: string
  /** Optional aria-label override; defaults to the placeholder. */
  ariaLabel?: string
  /** Story 3.6 — wall-only `min-h-[66px]` floor so the touch target
   * meets the 66 px wall-display standard (UX spec line 320 / NFR23).
   * Standard-mode (default `false`) keeps the existing implicit
   * height byte-identical. */
  wallMode?: boolean
}

/**
 * Story 3.3 — inline single-line entry creator at the bottom of List
 * widget bodies (UX spec line 337 / 369: "List widgets have inline
 * quick-add input").
 *
 * Look-and-feel parity with Story 2.5's Kanban `<InlineNewCard>`:
 * Enter commits, Escape clears, the input is disabled during the
 * round-trip. Two intentional differences with `<InlineNewCard>`:
 *
 *  - **No autoFocus on mount.** Inline cards open via the user clicking
 *    "+ Add a card" — autoFocus matches that intent. Widget bodies are
 *    always rendered, and grabbing focus inside one of N widgets on
 *    mount would steal focus from the user's other concerns. Click
 *    target only.
 *  - **No optimistic insert.** The realistic UX latency is acceptable
 *    and the realtime subscription (Story 2.9) will fan the new entry
 *    back into the list within ~1 s. Story 2.6 CalendarView's
 *    placeholder + rollback flow is heavier than what a glance widget
 *    needs.
 *
 * Errors surface inline (`role="alert"`) under the input. A failure
 * leaves the typed text in place so the user can retry without
 * re-typing.
 */
export function QuickAddInput({
  onCommit,
  placeholder: placeholderProp,
  ariaLabel,
  wallMode = false,
}: QuickAddInputProps) {
  const { t } = useTranslation('dashboard')
  const placeholder = placeholderProp ?? t('quickAdd.placeholder')
  const [draft, setDraft] = useState('')
  const [submitting, setSubmitting] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const submittingRef = useRef(false)
  const mountedRef = useRef(true)

  useEffect(() => {
    mountedRef.current = true
    return () => {
      mountedRef.current = false
    }
  }, [])

  const submit = async () => {
    if (submittingRef.current) return
    const trimmed = draft.trim()
    if (!trimmed) return
    submittingRef.current = true
    setSubmitting(true)
    setError(null)
    try {
      await onCommit(trimmed)
      // Skip the post-await state writes when the component already
      // unmounted (e.g. the user navigated away or removed the parent
      // widget while the round-trip was in flight). Mirrors the
      // mountedRef pattern used by the per-source widget bodies.
      if (!mountedRef.current) return
      setDraft('')
    } catch (err) {
      if (!mountedRef.current) return
      setError(apiErrorMessage(err, 'dashboard') ?? t('quickAdd.failed'))
    } finally {
      submittingRef.current = false
      if (mountedRef.current) setSubmitting(false)
    }
  }

  return (
    <div className="flex flex-col gap-1">
      <input
        type="text"
        className={`w-full rounded border border-input bg-background px-2 py-1 text-sm focus:outline-none focus:ring-1 focus:ring-ring disabled:opacity-60 pointer-coarse:min-h-11${wallMode ? ' min-h-[66px]' : ''}`}
        value={draft}
        placeholder={placeholder}
        aria-label={ariaLabel ?? placeholder}
        aria-busy={submitting}
        disabled={submitting}
        onChange={(e) => {
          setDraft(e.target.value)
          if (error) setError(null)
        }}
        onKeyDown={(e) => {
          if (e.key === 'Enter') {
            e.preventDefault()
            void submit()
          } else if (e.key === 'Escape') {
            e.preventDefault()
            setDraft('')
            setError(null)
          }
        }}
      />
      {error && (
        <p className="text-[11px] text-destructive" role="alert">
          {error}
        </p>
      )}
    </div>
  )
}
