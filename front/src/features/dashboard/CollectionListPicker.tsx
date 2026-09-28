import { useEffect, useId, useMemo, useState } from 'react'
import { Trans, useTranslation } from 'react-i18next'
import { listPageTree } from '@/lib/api'
import { apiErrorMessage } from '@/lib/errorMessages'
import { type Block } from '@/lib/types'
import { blockTitle } from '@/lib/utils'

interface CollectionListPickerProps {
  /** Currently selected collection id (controlled) — `undefined` when
   * nothing is selected yet. */
  value: string | undefined
  /** Called with the chosen collection's id — never with `undefined`. */
  onSelect: (collectionId: string) => void
  /** Optional empty-state element rendered when `listPageTree` returns
   * zero collections. Defaults to a friendly "Create a database first"
   * message; pass `null` to render nothing. */
  emptyState?: React.ReactNode
  /** Auto-focus the search input on mount — used inside popovers /
   * dialogs where focus management matters. Default true. */
  autoFocus?: boolean
}

/**
 * Story 3.2 — list-of-collections picker primitive. Extracted from
 * `RelationTargetPicker` (Story 2.10) so the widget picker (Step 2)
 * and the widget config dialog can share the same listing UX without
 * forking the popover wrapper.
 *
 * One-shot fetch via `listPageTree`; client-side substring filter on
 * the title (the result set is small enough that server-side
 * pagination is unnecessary at v1 scale — promote to a dedicated
 * `searchCollections` resolver only if user feedback shows ≥50
 * collections per workspace).
 *
 * Self-relation guards / popover wrapping are caller-side concerns
 * (this component is a bare list, no popover, no dialog).
 *
 * NOTE — `RelationTargetPicker.tsx:1-100` has parallel logic. A future
 * cleanup story can DRY them once the patterns settle. Keeping them
 * separate avoids a Story 2.10 refactor that's out of scope here.
 */
export function CollectionListPicker({
  value,
  onSelect,
  emptyState,
  autoFocus = true,
}: CollectionListPickerProps) {
  const { t } = useTranslation(['dashboard', 'common'])
  const [collections, setCollections] = useState<Block[] | null>(null)
  // The server's translated wording for the failure, '' when none is
  // known (the generic text is picked at render, in the current language).
  const [error, setError] = useState<string | null>(null)
  const [search, setSearch] = useState('')
  const inputId = useId()

  useEffect(() => {
    let cancelled = false
    listPageTree()
      .then((rows) => {
        if (cancelled) return
        setCollections(rows.filter((b) => b.type === 'collection' && b.alive))
        setError(null)
      })
      .catch((err) => {
        if (cancelled) return
        setError(apiErrorMessage(err, 'dashboard') ?? '')
      })
    return () => {
      cancelled = true
    }
  }, [])

  const filtered = useMemo(() => {
    if (!collections) return []
    const q = search.trim().toLowerCase()
    if (!q) return collections
    return collections.filter((c) =>
      blockTitle(c, t('common:untitledDatabase')).toLowerCase().includes(q),
    )
  }, [collections, search, t])

  if (error !== null) {
    return (
      <p
        role="alert"
        className="px-2 py-3 text-center text-sm text-destructive"
      >
        {error || t('collections.loadFailed')}
      </p>
    )
  }

  if (collections === null) {
    return (
      <p className="px-2 py-3 text-center text-sm text-muted-foreground">
        {t('collections.loading')}
      </p>
    )
  }

  if (collections.length === 0) {
    return (
      <>
        {emptyState ?? (
          <p
            data-testid="collection-list-empty"
            className="px-2 py-3 text-center text-sm text-muted-foreground"
          >
            {/* Review patch (P12) — AC8.3 wants a clickable nav back
             *  to home so the user can create a database. Plain `<a>`
             *  rather than react-router `<Link>` keeps this component
             *  Router-agnostic (it renders inside a popover and inside
             *  a dialog, both of which can be tested without a Router
             *  wrapper). The full page reload on click is acceptable
             *  for an empty-state escape hatch. */}
            <Trans
              t={t}
              i18nKey="collections.empty"
              components={{
                link: (
                  <a href="/" className="text-primary underline-offset-4 hover:underline" />
                ),
              }}
            />
          </p>
        )}
      </>
    )
  }

  return (
    <div className="flex flex-col gap-2">
      <label htmlFor={inputId} className="sr-only">
        {t('collections.filterLabel')}
      </label>
      <input
        id={inputId}
        type="text"
        autoFocus={autoFocus}
        value={search}
        onChange={(e) => setSearch(e.target.value)}
        placeholder={t('common:search.databasePlaceholder')}
        className="rounded border border-input bg-background px-2 py-1 text-sm focus:outline-none focus:ring-1 focus:ring-ring"
      />
      <ul
        role="listbox"
        aria-label={t('collections.listAriaLabel')}
        className="max-h-64 overflow-y-auto"
      >
        {filtered.length === 0 ? (
          <li className="px-2 py-3 text-center text-sm text-muted-foreground">
            {t('common:search.noResults')}
          </li>
        ) : (
          filtered.map((c) => {
            const selected = c.id === value
            return (
              <li key={c.id}>
                <button
                  type="button"
                  role="option"
                  aria-selected={selected}
                  onClick={() => onSelect(c.id)}
                  className={`w-full rounded px-2 py-1.5 text-left text-sm hover:bg-muted focus:outline-none focus:ring-1 focus:ring-ring ${
                    selected ? 'bg-muted font-medium' : ''
                  }`}
                >
                  {blockTitle(c, t('common:untitledDatabase'))}
                </button>
              </li>
            )
          })
        )}
      </ul>
    </div>
  )
}
