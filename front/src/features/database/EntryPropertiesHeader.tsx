import { useCallback, useEffect, useMemo, useRef, useState } from 'react'
import { Tag } from 'lucide-react'
import { toast } from 'sonner'
import { useTranslation } from 'react-i18next'
import { i18n } from '@/i18n'
import { getBlocksByIds, getPage } from '@/lib/api'
import { useBlockChangeSubscription } from '@/lib/useBlockChangeSubscription'
import {
  isComputedType,
  type Block,
  type EntryValues,
  type Property,
} from '@/lib/types'
import { blockTitle } from '@/lib/utils'
import { keepRefusedCell } from '@/lib/offline/kept'
import { saveEntryValues } from '@/features/offline/writes'
import { databaseErrorText } from './errorText'
import { semanticTagLabel } from './labels'
import { CellRenderer } from './cells'
import { rollupSourceIds } from './schema'
import { ItemMenu, ItemMenuItem } from '@/components/ui/item-menu'
import { isProtected } from '@/lib/crypto/values'
import { ProtectDialog } from '@/features/protection/ProtectDialog'
import { isProtectableType } from '@/features/protection/protectionText'

interface EntryPropertiesHeaderProps {
  entry: Block
  /** Parent collection — used for its `properties.schema`. */
  parent: Block
  /** Propagates the server response so the PageView can update its cached entry state. */
  onEntryUpdated: (updated: Block) => void
}

/**
 * Database-entry Properties Header — rendered at the top of a full-page
 * view when the page is a child of a collection (Story 2.3 AC5).
 *
 * Layout: a two-column `<dl>` (label → cell). The schema's first
 * property is always `Title` and is handled by the page header above —
 * we iterate `schema.slice(1)`. Each row reuses the same `CellRenderer`
 * dispatcher as the Table view so cell behavior stays consistent.
 */
export function EntryPropertiesHeader({
  entry,
  parent,
  onEntryUpdated,
}: EntryPropertiesHeaderProps) {
  const { t } = useTranslation('database')
  const schema = useMemo(() => {
    const raw = parent.properties.schema
    return Array.isArray(raw) ? (raw as Property[]) : []
  }, [parent.properties.schema])

  // compute-columns — fresher computed values fetched after a change in
  // a database our rollups read. Dropped as soon as the entry prop
  // itself changes (it then carries values at least as fresh).
  const [liveComputed, setLiveComputed] = useState<EntryValues | null>(null)
  useEffect(() => {
    setLiveComputed(null)
  }, [entry])
  const rollupSources = useMemo(() => rollupSourceIds(schema), [schema])
  useBlockChangeSubscription(
    useCallback(
      (event) => {
        if (!event.collectionId || !rollupSources.has(event.collectionId)) return
        getPage(entry.id)
          .then((fresh) => {
            const raw = fresh.properties.values
            const freshValues =
              typeof raw === 'object' && raw !== null ? (raw as EntryValues) : {}
            const computed: EntryValues = {}
            for (const p of schema) {
              if (isComputedType(p.type)) computed[p.name] = freshValues[p.name] ?? null
            }
            setLiveComputed(computed)
          })
          .catch(() => {
            // Keep the last computed values; the next load refreshes them.
          })
      },
      [rollupSources, entry.id, schema],
    ),
  )

  const values = useMemo(() => {
    const raw = entry.properties.values
    const base = typeof raw !== 'object' || raw === null ? {} : (raw as EntryValues)
    return liveComputed ? { ...base, ...liveComputed } : base
  }, [entry.properties.values, liveComputed])

  const handleCellCommit = async (propertyName: string, value: unknown) => {
    try {
      const updated = await saveEntryValues(entry, { [propertyName]: value }, { collection: parent })
      onEntryUpdated(updated)
    } catch (err) {
      // platform/work-offline — refused for good: the value is kept.
      const kept = keepRefusedCell(err, {
        entryId: entry.id,
        entryTitle: blockTitle(entry, ''),
        column: propertyName,
        value,
      })
      if (!kept) toast.error(databaseErrorText(err, t('entryProperties.updateFailed')))
    }
  }

  // Skip the Title row — it's the page H1.
  const rows = schema.slice(1)

  // Story 2.10 — resolve Relation chip titles via batched `blocksByIds`.
  // Single-entry view, but a row may have multiple Relation properties
  // pointing at different target collections; one batched fetch is
  // cheaper than per-cell resolution.
  const relationTargetIds = useMemo(() => {
    const out = new Set<string>()
    for (const p of rows) {
      if (p.type !== 'relation') continue
      const v = values[p.name]
      if (typeof v === 'string' && v) out.add(v)
    }
    return out
  }, [rows, values])

  const [resolvedRelations, setResolvedRelations] = useState<
    Map<string, Block | null>
  >(new Map())
  const relationFetchSeq = useRef(0)
  const idsKey = useMemo(
    () => Array.from(relationTargetIds).sort().join(','),
    [relationTargetIds],
  )
  useEffect(() => {
    if (relationTargetIds.size === 0) return
    const missing = Array.from(relationTargetIds).filter(
      (id) => !resolvedRelations.has(id),
    )
    if (missing.length === 0) return
    const seq = ++relationFetchSeq.current
    void getBlocksByIds(missing)
      .then((found) => {
        if (seq !== relationFetchSeq.current) return
        setResolvedRelations((prev) => {
          const next = new Map(prev)
          const foundIds = new Set(found.map((r) => r.id))
          for (const id of missing) {
            next.set(id, foundIds.has(id) ? found.find((r) => r.id === id)! : null)
          }
          return next
        })
      })
      .catch(() => {
        if (seq !== relationFetchSeq.current) return
        setResolvedRelations((prev) => {
          const next = new Map(prev)
          for (const id of missing) next.set(id, null)
          return next
        })
      })
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [idsKey])

  if (rows.length === 0) return null

  return (
    <section
      aria-label={t('entryProperties.ariaLabel')}
      className="mt-4 rounded-md border border-border/60 bg-muted/20 p-4"
    >
      <dl className="grid grid-cols-[160px_1fr] items-center gap-x-4 gap-y-2">
        {rows.map((property) => {
          let resolvedTarget: Block | null | undefined
          if (property.type === 'relation') {
            const stored = values[property.name]
            if (typeof stored === 'string' && stored) {
              resolvedTarget = resolvedRelations.has(stored)
                ? resolvedRelations.get(stored)
                : undefined
            }
          }
          return (
            <PropertyRow
              key={property.name}
              property={property}
              value={values[property.name]}
              entry={entry}
              parent={parent}
              resolvedRelationTarget={resolvedTarget}
              onCommit={(v) => void handleCellCommit(property.name, v)}
            />
          )
        })}
      </dl>
    </section>
  )
}

interface PropertyRowProps {
  property: Property
  value: unknown
  entry: Block
  parent: Block
  resolvedRelationTarget?: Block | null
  onCommit: (next: unknown) => void
}

function PropertyRow({
  property,
  value,
  entry,
  parent,
  resolvedRelationTarget,
  onCommit,
}: PropertyRowProps) {
  const { t } = useTranslation(['database', 'common', 'protection'])
  const hasSemanticTags = (property.semanticTags?.length ?? 0) > 0
  // access/enforce-encryption-tiers — one value of an ordinary column
  // can be protected on its own, from the row's item menu.
  const type = property.type
  const canProtect =
    isProtectableType(type) && !property.protection && !isProtected(value)
  const [protecting, setProtecting] = useState(false)
  const label = (
    <dt
      className="flex items-center gap-1.5 text-sm text-muted-foreground"
      tabIndex={canProtect ? 0 : undefined}
    >
      <span>{property.name}</span>
      {hasSemanticTags && (
        <Tag
          size={12}
          aria-label={semanticTagsLabel(property)}
          className="text-muted-foreground"
        />
      )}
    </dt>
  )
  return (
    <>
      {canProtect ? (
        <ItemMenu render={label} finalFocus={false}>
          <ItemMenuItem onClick={() => setTimeout(() => setProtecting(true))}>
            {t('protection:menu.protect')}
          </ItemMenuItem>
        </ItemMenu>
      ) : (
        label
      )}
      {canProtect && (
        <ProtectDialog
          open={protecting}
          onOpenChange={setProtecting}
          type={type}
          initialValue={value}
          replacesClearValue={value != null && value !== ''}
          onSealed={(sealed) => onCommit(sealed)}
        />
      )}
      <dd>
        <CellRenderer
          property={property}
          value={value}
          onCommit={onCommit}
          ariaLabel={t('table.cellAriaLabel', {
            property: property.name,
            title: blockTitle(entry, t('common:untitled')),
          })}
          resolvedRelationTarget={resolvedRelationTarget}
          sourceEntryId={entry.id}
          sourceCollectionId={parent.id}
        />
      </dd>
    </>
  )
}

function semanticTagsLabel(property: Property): string {
  const tags = property.semanticTags ?? []
  if (tags.length === 0) return ''
  return i18n.t('database:entryProperties.markedAs', {
    tags: tags.map(semanticTagLabel).join(', '),
  })
}
