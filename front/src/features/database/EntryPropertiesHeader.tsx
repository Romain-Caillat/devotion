import { useEffect, useMemo, useRef, useState } from 'react'
import { Tag } from 'lucide-react'
import { toast } from 'sonner'
import { getBlocksByIds, updateEntryValues } from '@/lib/api'
import {
  SEMANTIC_TAG_LABELS,
  type Block,
  type EntryValues,
  type Property,
} from '@/lib/types'
import { blockTitle, errorMessage } from '@/lib/utils'
import { CellRenderer } from './cells'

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
  const schema = useMemo(() => {
    const raw = parent.properties.schema
    return Array.isArray(raw) ? (raw as Property[]) : []
  }, [parent.properties.schema])

  const values = useMemo(() => {
    const raw = entry.properties.values
    if (typeof raw !== 'object' || raw === null) return {}
    return raw as EntryValues
  }, [entry.properties.values])

  const handleCellCommit = async (propertyName: string, value: unknown) => {
    try {
      const updated = await updateEntryValues(entry.id, {
        [propertyName]: value,
      })
      onEntryUpdated(updated)
    } catch (err) {
      toast.error(errorMessage(err, 'Failed to update property'))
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
      aria-label="Entry properties"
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
  const hasSemanticTags = (property.semanticTags?.length ?? 0) > 0
  return (
    <>
      <dt className="flex items-center gap-1.5 text-sm text-muted-foreground">
        <span>{property.name}</span>
        {hasSemanticTags && (
          <Tag
            size={12}
            aria-label={semanticTagsLabel(property)}
            className="text-muted-foreground"
          />
        )}
      </dt>
      <dd>
        <CellRenderer
          property={property}
          value={value}
          onCommit={onCommit}
          ariaLabel={`${property.name} for entry ${blockTitle(entry, 'Untitled')}`}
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
  const labels = tags.map((t) => SEMANTIC_TAG_LABELS[t] ?? t).join(', ')
  return `marked as ${labels}`
}
