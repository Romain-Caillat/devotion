import { useEffect, useId, useLayoutEffect, useRef, useState } from 'react'
import { createPortal } from 'react-dom'
import { useNavigate } from 'react-router'
import { useTranslation } from 'react-i18next'
import { Link2, Pencil } from 'lucide-react'
import type { Block, Property } from '@/lib/types'
import { useEntryPath } from '@/lib/entryPath'
import {
  createEntry,
  searchCollectionEntries,
} from '@/lib/api'
import { useDebouncedEffect } from '@/lib/useDebouncedEffect'
import { blockTitle } from '@/lib/utils'
import { databaseErrorText } from '../errorText'

interface RelationCellProps {
  /** Schema entry — MUST have type === 'relation' and a `targetCollectionId`. */
  property: Property
  /** Stored cell value (target entry's UUID string) or null/undefined. */
  value: unknown
  /**
   * Pre-resolved target Block if the parent view has it cached, or
   * `null` when the id is unresolvable (deleted, never existed).
   * `undefined` means "not yet resolved" — render a transient placeholder
   * rather than the "Unresolved" chip while batched fetch is in flight.
   */
  resolvedTarget: Block | null | undefined
  /** Source entry id — passed as the self-relation guard when source.collectionId === property.targetCollectionId. */
  sourceEntryId: string
  /** Source collection id — used to detect the self-relation case. */
  sourceCollectionId: string
  /** Emit the new value (target UUID string) or null to clear. */
  onCommit: (next: string | null) => void
  ariaLabel: string
  alwaysEditing?: boolean
  /** The link only: no picker. */
  readOnly?: boolean
}

/**
 * Story 2.10 — Relation cell. Single-target only (Notion-style multi-
 * relation arrays are explicitly out of scope for v1, see story §Out of
 * scope). Read-mode renders a clickable chip that navigates to the
 * target's page; edit-mode opens a debounced server-search popover with
 * an inline "Create new entry" affordance.
 *
 * Mirrors `SelectCell`'s portal-listbox + outside-click + ArrowKey
 * pattern verbatim — same UX, same a11y semantics. The only structural
 * difference is the search backend: SelectCell filters a closed option
 * list client-side, RelationCell calls `searchCollectionEntries` over
 * a 150 ms debounce so a 10k-entry target collection never lands in the
 * DOM at once (NFR3).
 */
export function RelationCell({
  property,
  value,
  resolvedTarget,
  sourceEntryId,
  sourceCollectionId,
  onCommit,
  ariaLabel,
  alwaysEditing,
  readOnly = false,
}: RelationCellProps) {
  const { t } = useTranslation(['database', 'common'])
  const navigate = useNavigate()
  const entryPath = useEntryPath()
  const targetCollectionId = property.targetCollectionId
  const stored = typeof value === 'string' && value ? value : null

  const [editing, setEditing] = useState(alwaysEditing ?? false)
  const [search, setSearch] = useState('')
  const [results, setResults] = useState<Block[]>([])
  const [highlightIdx, setHighlightIdx] = useState(0)
  // Self-relation guard: if the parent entry sits in the same target
  // collection, drop its own id from the picker so a user can't pick
  // "self" as the relation target. AC3.3.
  const excludeEntryId =
    targetCollectionId === sourceCollectionId ? sourceEntryId : undefined
  // `dismissed` mirrors SelectCell — close the listbox in alwaysEditing
  // mode without unmounting the input (InlineNewRow keeps the cell
  // editable until the row commits).
  const [dismissed, setDismissed] = useState(false)
  const [loading, setLoading] = useState(false)
  const [searchError, setSearchError] = useState<string | null>(null)
  const inputRef = useRef<HTMLInputElement>(null)
  const listboxRef = useRef<HTMLUListElement>(null)
  const triggerRef = useRef<HTMLButtonElement>(null)
  const listboxId = useId()
  // Story 2.4 / 2.9 Bug-D pattern: monotonically-increasing sequence
  // number guards against stale-arrival of an older fetch overwriting a
  // newer one. `useDebouncedEffect`'s cleanup only clears the pending
  // setTimeout — it does NOT cancel an already-fired in-flight fetch.
  const searchSeq = useRef(0)
  const [popupPos, setPopupPos] = useState<{
    left: number
    top: number
    width: number
  } | null>(null)

  // Reset editing-time state on every open transition.
  useEffect(() => {
    if (editing) {
      setSearch('')
      setHighlightIdx(0)
      setDismissed(false)
      setSearchError(null)
      requestAnimationFrame(() => inputRef.current?.focus())
    }
  }, [editing])

  // Debounced server search at 150ms (Story 2.10 AC3). On open, an empty
  // query returns the most-recently-updated 50 entries via the same code
  // path; the user immediately sees a usable picker without typing.
  useDebouncedEffect(
    () => {
      if (!editing || !targetCollectionId) return
      const seq = ++searchSeq.current
      setLoading(true)
      setSearchError(null)
      searchCollectionEntries(targetCollectionId, search, { excludeEntryId })
        .then((rows) => {
          if (seq !== searchSeq.current) return
          setResults(rows)
          setLoading(false)
        })
        .catch((err) => {
          if (seq !== searchSeq.current) return
          setSearchError(databaseErrorText(err, t('cells.relation.searchFailed')))
          setResults([])
          setLoading(false)
        })
    },
    [editing, search, targetCollectionId, excludeEntryId],
    150,
  )

  // Outside-click dismiss for the portaled listbox (mirror SelectCell).
  useEffect(() => {
    if (!editing || dismissed) return
    const handler = (e: MouseEvent) => {
      const target = e.target as Node | null
      if (!target) return
      if (inputRef.current?.contains(target)) return
      if (listboxRef.current?.contains(target)) return
      setDismissed(true)
      if (!alwaysEditing) setEditing(false)
    }
    document.addEventListener('mousedown', handler)
    return () => document.removeEventListener('mousedown', handler)
  }, [editing, dismissed, alwaysEditing])

  // Track input position for the portaled listbox.
  useLayoutEffect(() => {
    if (!editing) {
      setPopupPos(null)
      return
    }
    const update = () => {
      const r = inputRef.current?.getBoundingClientRect()
      if (!r) return
      setPopupPos({ left: r.left, top: r.bottom + 4, width: Math.max(r.width, 240) })
    }
    update()
    window.addEventListener('resize', update)
    window.addEventListener('scroll', update, true)
    return () => {
      window.removeEventListener('resize', update)
      window.removeEventListener('scroll', update, true)
    }
  }, [editing])

  const commit = (block: Block | null) => {
    onCommit(block ? block.id : null)
    if (!alwaysEditing) {
      setEditing(false)
      // Return focus to the trigger button so keyboard users keep their
      // place after a commit.
      requestAnimationFrame(() => triggerRef.current?.focus())
    }
  }

  // "Create new entry" inline affordance (AC3.1). Creates a blank entry
  // in the target collection (only the title is set), then auto-selects
  // it as the relation target.
  const handleCreate = async () => {
    if (!targetCollectionId) return
    const title = search.trim() || undefined
    try {
      const created = await createEntry(targetCollectionId, { title })
      commit(created)
    } catch (err) {
      setSearchError(databaseErrorText(err, t('cells.relation.createFailed')))
    }
  }

  // Read-mode chip — never renders edit UI when not editing.
  if (!editing) {
    if (readOnly && !(stored && resolvedTarget)) {
      return (
        <span className="block truncate px-2 py-1 text-sm text-muted-foreground">
          {stored && resolvedTarget === null ? t('cells.relation.unresolved') : '—'}
        </span>
      )
    }
    if (!stored) {
      return (
        <button
          ref={triggerRef}
          type="button"
          className="w-full truncate px-2 py-1 text-left text-sm text-muted-foreground hover:bg-muted focus:outline-none focus:ring-2 focus:ring-ring"
          aria-label={ariaLabel}
          onClick={() => setEditing(true)}
        >
          —
        </button>
      )
    }

    // Resolved: the title opens the entry, the rest of the cell changes
    // it. Unresolved: muted, no navigation, a click opens the picker.
    if (resolvedTarget) {
      const title = blockTitle(resolvedTarget, t('common:untitled'))
      return (
        <div className="group/relation flex items-stretch gap-1 px-2 py-1">
          <button
            ref={triggerRef}
            type="button"
            className="inline-flex min-w-0 items-center gap-1 rounded bg-muted/60 pointer-coarse:min-h-11 px-1.5 py-0.5 text-xs text-foreground hover:bg-muted focus:outline-none focus:ring-2 focus:ring-ring"
            aria-label={t('cells.relation.openAriaLabel', { title })}
            onClick={() => navigate(entryPath(resolvedTarget.id))}
            onKeyDown={(e) => {
              // Enter navigates (default <button> behaviour), Space opens
              // the picker for a quick re-pick.
              if (e.key === ' ' && !readOnly) {
                e.preventDefault()
                setEditing(true)
              }
            }}
          >
            <Link2 size={11} aria-hidden="true" />
            <span className="truncate">{title}</span>
          </button>
          {!readOnly && (
            <button
              type="button"
              className="flex min-h-6 min-w-6 flex-1 items-center justify-end rounded px-1 text-muted-foreground hover:bg-muted focus:outline-none focus:ring-2 focus:ring-ring pointer-coarse:min-h-11 pointer-coarse:min-w-11"
              aria-label={t('cells.relation.changeAriaLabel', { label: ariaLabel })}
              title={t('cells.relation.change')}
              onClick={() => setEditing(true)}
            >
              <Pencil
                size={12}
                aria-hidden="true"
                className="opacity-0 group-focus-within/relation:opacity-100 group-hover/relation:opacity-100 pointer-coarse:opacity-100"
              />
            </button>
          )}
        </div>
      )
    }

    // Unresolved (target deleted / never existed). Click opens picker;
    // does NOT navigate. Backspace from popover empty-state clears.
    if (resolvedTarget === null) {
      return (
        <button
          ref={triggerRef}
          type="button"
          className="inline-flex items-center gap-1 px-2 py-1 text-left text-xs text-muted-foreground line-through hover:bg-muted focus:outline-none focus:ring-2 focus:ring-ring"
          aria-label={t('cells.relation.unresolvedAriaLabel')}
          onClick={() => setEditing(true)}
        >
          <Link2 size={11} aria-hidden="true" />
          {t('cells.relation.unresolved')}
        </button>
      )
    }

    // resolvedTarget === undefined → batched fetch in flight. Render a
    // transient placeholder (NOT "Unresolved") so the chip doesn't flicker
    // through the wrong state on first paint.
    return (
      <button
        ref={triggerRef}
        type="button"
        className="inline-flex items-center gap-1 px-2 py-1 text-left text-xs text-muted-foreground hover:bg-muted focus:outline-none focus:ring-2 focus:ring-ring"
        aria-label={ariaLabel}
        onClick={() => setEditing(true)}
      >
        <Link2 size={11} aria-hidden="true" />
        <span className="opacity-60">…</span>
      </button>
    )
  }

  // Edit-mode picker.
  return (
    <div
      className="relative w-full"
      onBlur={(e) => {
        if (
          !e.currentTarget.contains(e.relatedTarget as Node | null) &&
          !alwaysEditing
        ) {
          setEditing(false)
        }
      }}
    >
      <input
        ref={inputRef}
        type="text"
        role="combobox"
        aria-label={ariaLabel}
        aria-expanded="true"
        aria-autocomplete="list"
        aria-controls={listboxId}
        // Code-review fix (AC14): wire `aria-activedescendant` so screen
        // readers announce the highlighted option as the user navigates
        // with arrow keys. Bound to the option `<li>`'s synthetic id.
        aria-activedescendant={
          results.length > 0 && highlightIdx < results.length
            ? `${listboxId}-opt-${results[highlightIdx].id}`
            : undefined
        }
        className="w-full rounded border border-input bg-background px-2 py-1 text-sm focus:outline-none focus:ring-2 focus:ring-ring"
        value={search}
        placeholder={t('cells.relation.searchPlaceholder')}
        onFocus={() => setDismissed(false)}
        onChange={(e) => {
          if (dismissed) setDismissed(false)
          setSearch(e.target.value)
        }}
        onKeyDown={(e) => {
          if (e.key === 'ArrowDown') {
            e.preventDefault()
            setHighlightIdx((i) => Math.min(i + 1, results.length - 1))
          } else if (e.key === 'ArrowUp') {
            e.preventDefault()
            setHighlightIdx((i) => Math.max(i - 1, 0))
          } else if (e.key === 'Enter') {
            e.preventDefault()
            const block = results[highlightIdx]
            if (block) {
              commit(block)
            } else if (search) {
              // Code-review fix: was `search.trim()` — whitespace-only
              // input would no-op silently. Fall through to handleCreate
              // for any non-empty input (handleCreate trims internally
              // and passes `undefined` to createEntry, which falls back
              // to "Untitled" — same shape Notion uses).
              void handleCreate()
            }
          } else if (e.key === 'Escape') {
            e.preventDefault()
            setDismissed(true)
            if (!alwaysEditing) setEditing(false)
          } else if (e.key === 'Backspace' && search === '' && stored) {
            e.preventDefault()
            commit(null)
          }
        }}
      />
      {popupPos &&
        !dismissed &&
        createPortal(
          <ul
            ref={listboxRef}
            id={listboxId}
            role="listbox"
            aria-label={t('cells.relation.listAriaLabel', { name: property.name })}
            aria-busy={loading}
            className="fixed z-50 max-h-72 overflow-y-auto rounded border border-border bg-popover p-1 shadow-md"
            style={{
              left: popupPos.left,
              top: popupPos.top,
              width: popupPos.width,
            }}
          >
            {loading && results.length === 0 && (
              <li className="px-2 py-1 text-xs text-muted-foreground">
                {t('common:status.loading')}
              </li>
            )}
            {searchError && (
              <li
                role="alert"
                className="px-2 py-1 text-xs text-destructive"
              >
                {searchError}
              </li>
            )}
            {!loading &&
              !searchError &&
              results.length === 0 &&
              search.trim() === '' && (
                <li className="px-2 py-1 text-xs text-muted-foreground">
                  {t('cells.relation.empty')}
                </li>
              )}
            {!loading &&
              !searchError &&
              results.length === 0 &&
              search.trim() !== '' && (
                <li className="px-2 py-1 text-xs text-muted-foreground">
                  {t('cells.relation.noMatch', { query: search.trim() })}
                </li>
              )}
            {results.map((block, idx) => {
              const title = blockTitle(block, t('common:untitled'))
              return (
                <li
                  key={block.id}
                  id={`${listboxId}-opt-${block.id}`}
                  role="option"
                  aria-selected={idx === highlightIdx}
                  className={`cursor-pointer rounded px-2 py-1 text-sm ${
                    idx === highlightIdx ? 'bg-muted' : ''
                  }`}
                  onMouseEnter={() => setHighlightIdx(idx)}
                  onMouseDown={(e) => {
                    e.preventDefault()
                    commit(block)
                  }}
                >
                  <span className="inline-flex items-center gap-1">
                    <Link2 size={11} aria-hidden="true" />
                    <span className="truncate">{title}</span>
                  </span>
                </li>
              )
            })}
            {search.trim() !== '' && !searchError && (
              <li role="option" aria-selected="false">
                <button
                  type="button"
                  className="w-full rounded px-2 py-1 text-left text-xs text-muted-foreground hover:bg-muted hover:text-foreground"
                  onMouseDown={(e) => {
                    e.preventDefault()
                    void handleCreate()
                  }}
                  aria-label={t('cells.relation.createAriaLabel', { query: search.trim() })}
                >
                  {t('cells.relation.create', { query: search.trim() })}
                </button>
              </li>
            )}
            {stored && (
              <li>
                <button
                  type="button"
                  className="w-full rounded px-2 py-1 text-left text-xs text-muted-foreground hover:bg-muted"
                  onMouseDown={(e) => {
                    e.preventDefault()
                    commit(null)
                  }}
                >
                  {t('cells.clearSelection')}
                </button>
              </li>
            )}
          </ul>,
          document.body,
        )}
    </div>
  )
}
