import { useState } from 'react'
import { Link } from 'react-router'
import { useTranslation } from 'react-i18next'
import { ChevronDown, ChevronRight, Plus } from 'lucide-react'
import { useEntryPath } from '@/lib/entryPath'
import type { Block, Property } from '@/lib/types'
import { blockTitle } from '@/lib/utils'
import { CellRenderer } from './cells'
import { pickPreviews } from './cardPreviews'
import { EntryMenu } from './EntryMenu'
import type { EntryActions } from './useEntryActions'

interface EntryCardListProps {
  entries: Block[]
  /** Group-by buckets, in display order; `null` renders one flat list. */
  groups: { value: string; entries: Block[] }[] | null
  schema: Property[]
  loading: boolean
  error: string | null
  /** Omitted on the read-only guest surface: no create button. */
  onCreate?: () => Promise<void>
  /** The table's entry menu, opened by a long press on a card. */
  actions?: EntryActions
}

/**
 * `platform/adapt-mobile-layout` — the Table view on a phone.
 *
 * A table with a column per property only fits a phone by scrolling
 * sideways and aiming at 30px-high cells. Each entry becomes a
 * full-width card instead — title plus its first filled properties —
 * that opens the entry page on tap, where every property is editable
 * with a finger. Filters, sorts and grouping are the table's own, so
 * switching between phone and desktop shows the same entries in the
 * same order. A long press on a card opens the same entry menu as a
 * row's title on desktop.
 */
export function EntryCardList({
  entries,
  groups,
  schema,
  loading,
  error,
  onCreate,
  actions,
}: EntryCardListProps) {
  const { t } = useTranslation(['databaseLayouts', 'common'])
  const [collapsed, setCollapsed] = useState<Set<string>>(new Set())
  const [creating, setCreating] = useState(false)

  const toggle = (value: string) =>
    setCollapsed((prev) => {
      const next = new Set(prev)
      if (next.has(value)) next.delete(value)
      else next.add(value)
      return next
    })

  const handleCreate = async () => {
    if (!onCreate || creating) return
    setCreating(true)
    try {
      await onCreate()
    } finally {
      setCreating(false)
    }
  }

  return (
    // Bottom padding keeps the last card clear of the floating create button.
    <div className="flex flex-col gap-2 pb-20">
      {loading && entries.length === 0 && (
        <p className="px-1 py-2 text-sm text-muted-foreground">{t('shared.loadingEntries')}</p>
      )}
      {error && (
        <p role="alert" className="px-1 py-2 text-sm text-destructive">
          {error}
        </p>
      )}
      {groups === null ? (
        <CardList entries={entries} schema={schema} actions={actions} />
      ) : (
        groups.map((group) => {
          const expanded = !collapsed.has(group.value)
          return (
            <section key={group.value} className="flex flex-col gap-2">
              <button
                type="button"
                onClick={() => toggle(group.value)}
                aria-expanded={expanded}
                aria-label={t('cardList.toggleGroup', { group: group.value })}
                className="flex min-h-11 items-center gap-1.5 rounded-md px-1 text-left text-sm font-medium text-foreground focus:outline-none focus-visible:ring-2 focus-visible:ring-ring"
              >
                {expanded ? (
                  <ChevronDown size={16} aria-hidden />
                ) : (
                  <ChevronRight size={16} aria-hidden />
                )}
                <span>{group.value}</span>
                <span className="text-muted-foreground">· {group.entries.length}</span>
              </button>
              {expanded && <CardList entries={group.entries} schema={schema} actions={actions} />}
            </section>
          )
        })
      )}
      {onCreate && (
        <button
          type="button"
          onClick={handleCreate}
          disabled={creating}
          aria-label={t('shared.createNew')}
          className="flex min-h-11 items-center justify-center gap-1.5 rounded-lg border border-dashed border-border text-sm text-muted-foreground focus:outline-none focus-visible:ring-2 focus-visible:ring-ring disabled:opacity-50"
        >
          <Plus size={16} aria-hidden />
          {t('shared.newEntry')}
        </button>
      )}
    </div>
  )
}

function CardList({
  entries,
  schema,
  actions,
}: {
  entries: Block[]
  schema: Property[]
  actions?: EntryActions
}) {
  const { t } = useTranslation(['databaseLayouts', 'common'])
  const entryPath = useEntryPath()
  if (entries.length === 0) return null
  return (
    <ul className="flex flex-col gap-2">
      {entries.map((entry) => {
        const title = blockTitle(entry, t('common:untitled'))
        const previews = pickPreviews(entry, schema, { cap: 4 })
        return (
          <li key={entry.id}>
            <EntryMenu
              entry={entry}
              {...actions}
              disabled={!actions}
              render={
                <Link
                  to={entryPath(entry.id)}
                  aria-label={t('cardList.openEntry', { title })}
                  className="flex min-h-11 flex-col gap-1 rounded-lg border border-border bg-background px-3 py-2.5 text-left shadow-sm focus:outline-none focus-visible:ring-2 focus-visible:ring-ring"
                >
                  <span className="truncate text-sm font-medium text-foreground">{title}</span>
                  {previews.length > 0 && (
                    <dl className="grid grid-cols-[auto_1fr] gap-x-3 gap-y-0.5 text-xs text-muted-foreground">
                      {previews.map(({ property, value }) => (
                        <div key={property.name} className="contents">
                          <dt className="truncate">{property.name}</dt>
                          <dd className="min-w-0 truncate">
                            <CellRenderer
                              property={property}
                              value={value}
                              onCommit={NOOP}
                              ariaLabel={t('shared.previewLabel', { name: property.name })}
                              variant="card"
                            />
                          </dd>
                        </div>
                      ))}
                    </dl>
                  )}
                </Link>
              }
            />
          </li>
        )
      })}
    </ul>
  )
}

const NOOP = () => {}
