import { useEffect, useId, useMemo, useState } from 'react'
import { useTranslation } from 'react-i18next'
import { i18n } from '@/i18n'
import { Popover, PopoverContent, PopoverTrigger } from '@/components/ui/popover'
import { listPageTree } from '@/lib/api'
import { type Block } from '@/lib/types'
import { blockTitle } from '@/lib/utils'
import { databaseErrorText } from './errorText'

interface RelationTargetPickerProps {
  /** Currently selected target collection id (controlled). */
  value: string | undefined
  onChange: (id: string | undefined) => void
}

/**
 * Story 2.10 — target-collection picker rendered inside `<PropertyEditor>`
 * when the user picks `type === 'relation'`. Lists every alive
 * `collection`-typed block in the system; client-side filter on the
 * search query.
 *
 * The list is small (single-user, O(10s) collections) so the existing
 * `listPageTree` REST endpoint is enough — server-side pagination /
 * search is overkill at this scale and would duplicate the path that
 * `searchCollectionEntries` already covers for the cell picker.
 *
 * Self-relations are intentionally allowed (AC1): a "Tasks" database
 * with a "Parent task" Relation property pointing at itself is a real
 * use case (hierarchies). The picker does NOT auto-pre-select the
 * current collection — users explicitly choose.
 */
export function RelationTargetPicker({
  value,
  onChange,
}: RelationTargetPickerProps) {
  const { t } = useTranslation(['database', 'common'])
  const untitled = t('common:untitledDatabase')
  const [open, setOpen] = useState(false)
  const [collections, setCollections] = useState<Block[] | null>(null)
  const [error, setError] = useState<string | null>(null)
  const [search, setSearch] = useState('')
  const id = useId()

  // Fetch once per popover open. Cheap and avoids stale data after the
  // user creates a new database in another tab.
  useEffect(() => {
    if (!open) return
    let cancelled = false
    listPageTree()
      .then((rows) => {
        if (cancelled) return
        // Filter to alive collection-typed blocks. `listPageTree`
        // returns both pages and collections per its docstring at
        // back/src/db/blocks.rs:101-106.
        setCollections(
          rows.filter((b) => b.type === 'collection' && b.alive),
        )
        setError(null)
      })
      .catch((err) => {
        if (cancelled) return
        setError(databaseErrorText(err, i18n.t('database:relationTarget.loadFailed')))
      })
    return () => {
      cancelled = true
    }
  }, [open])

  const filtered = useMemo(() => {
    if (!collections) return []
    const q = search.trim().toLowerCase()
    if (!q) return collections
    return collections.filter((c) =>
      blockTitle(c, untitled).toLowerCase().includes(q),
    )
  }, [collections, search, untitled])

  const selected = collections?.find((c) => c.id === value)

  return (
    <div className="flex flex-col gap-1 text-xs">
      <span className="font-medium text-foreground">{t('relationTarget.label')}</span>
      <Popover open={open} onOpenChange={setOpen}>
        <PopoverTrigger
          type="button"
          className="rounded border border-input bg-background px-2 py-1 text-left text-sm hover:bg-muted focus:outline-none focus:ring-1 focus:ring-ring"
          aria-label={t('relationTarget.pickAriaLabel')}
          aria-haspopup="listbox"
          aria-expanded={open}
        >
          {selected ? (
            <span>{blockTitle(selected, untitled)}</span>
          ) : value ? (
            // value set but not yet loaded into `collections` (popover
            // never opened on this mount). Show the id as a placeholder
            // so the editor doesn't claim "Pick…" when something IS set.
            <span className="text-muted-foreground">{t('relationTarget.selected')}</span>
          ) : (
            <span className="text-muted-foreground">{t('relationTarget.placeholder')}</span>
          )}
        </PopoverTrigger>
        <PopoverContent
          sheet
          align="start"
          className="w-72 p-2"
          aria-label={t('relationTarget.pickerAriaLabel')}
        >
          <input
            type="text"
            className="mb-2 w-full rounded border border-input bg-background px-2 py-1 text-sm focus:outline-none focus:ring-1 focus:ring-ring"
            value={search}
            onChange={(e) => setSearch(e.target.value)}
            placeholder={t('common:search.databasePlaceholder')}
            aria-label={t('relationTarget.searchAriaLabel')}
            aria-controls={id}
          />
          {error && (
            <p role="alert" className="text-[11px] text-destructive">
              {error}
            </p>
          )}
          {!error && collections == null && (
            <p className="text-xs text-muted-foreground">{t('common:status.loading')}</p>
          )}
          {!error && collections != null && filtered.length === 0 && (
            <p className="text-xs text-muted-foreground">
              {collections.length === 0
                ? t('relationTarget.noDatabases')
                : t('common:search.noResults')}
            </p>
          )}
          <ul id={id} role="listbox" aria-label={t('relationTarget.listAriaLabel')}>
            {filtered.map((c) => (
              <li
                key={c.id}
                role="option"
                aria-selected={c.id === value}
                className={`cursor-pointer rounded px-2 py-1 text-sm ${
                  c.id === value ? 'bg-muted' : 'hover:bg-muted'
                }`}
                onMouseDown={(e) => {
                  e.preventDefault()
                  onChange(c.id)
                  setOpen(false)
                }}
              >
                {blockTitle(c, untitled)}
              </li>
            ))}
          </ul>
        </PopoverContent>
      </Popover>
    </div>
  )
}
