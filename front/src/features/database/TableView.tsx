import { useCallback, useEffect, useMemo, useState } from 'react'
import { toast } from 'sonner'
import {
  createEntry,
  listCollectionEntries,
  updateEntryValues,
} from '@/lib/api'
import { useBlockChangeSubscription } from '@/lib/useBlockChangeSubscription'
import { type Block, type EntryValues, type Property } from '@/lib/types'
import { blockTitle, errorMessage } from '@/lib/utils'
import { PropertyEditor } from './PropertyEditor'
import { CellRenderer } from './cells'
import { InlineNewRow } from './InlineNewRow'
import { TitleCell } from './TitleCell'

interface TableViewProps {
  collection: Block
  onCollectionUpdated: (block: Block) => void
}

/**
 * Table view — Story 2.3 brings it to life.
 *
 * Fetches the collection's entries via the `collectionEntries` GraphQL
 * query, renders one row per entry with a `CellRenderer` per cell, and
 * hosts the inline new-row editor at the bottom.
 *
 * Realtime: subscribes to `blockChanged` and refetches the entry list
 * when any `page`-typed event fires (false positives are cheap; the
 * filter lives client-side until a parameterized subscription is
 * warranted — see Story 2.3 Task 9.3 and Latest Tech Notes).
 *
 * Title is read-only in the Table (clicking navigates to the full page)
 * — see §Data Model for the two-sources-of-truth rule.
 */
export function TableView({ collection, onCollectionUpdated }: TableViewProps) {
  const schemaResult = useMemo(
    () => parseSchema(collection.properties),
    [collection.properties],
  )

  const [entries, setEntries] = useState<Block[]>([])
  const [loadingEntries, setLoadingEntries] = useState(true)
  const [entriesError, setEntriesError] = useState<string | null>(null)
  const [inlineRowOpen, setInlineRowOpen] = useState(false)
  const [inlineRowError, setInlineRowError] = useState<string | null>(null)
  const [inlineRowKey, setInlineRowKey] = useState(0)

  const refetchEntries = useCallback(async () => {
    try {
      const list = await listCollectionEntries(collection.id)
      setEntries(list)
      setEntriesError(null)
    } catch (err) {
      setEntriesError(errorMessage(err, 'Failed to load entries'))
    } finally {
      setLoadingEntries(false)
    }
  }, [collection.id])

  useEffect(() => {
    void refetchEntries()
  }, [refetchEntries])

  // Realtime: any page-typed change (our entries are pages) triggers a
  // refetch. Filtering by parent would require an extra lookup per event
  // — cheap enough to just refetch on every hit (the urql cache also
  // mutes duplicate queries).
  useBlockChangeSubscription(
    useCallback(
      (event) => {
        if (event.blockType === 'page') {
          void refetchEntries()
        } else if (event.blockType === 'collection' && event.id === collection.id) {
          // Schema changes come via the parent's own re-fetch path
          // (DatabaseView owns the collection state). Nothing to do here.
        }
      },
      [collection.id, refetchEntries],
    ),
  )

  if (schemaResult.kind === 'error') {
    return (
      <div
        role="alert"
        className="flex flex-1 items-center justify-center text-sm text-destructive"
      >
        <p>Database schema is malformed: {schemaResult.message}</p>
      </div>
    )
  }

  const schema = schemaResult.value

  const handleCellCommit = async (
    entry: Block,
    propertyName: string,
    value: unknown,
  ) => {
    try {
      const updated = await updateEntryValues(entry.id, {
        [propertyName]: value,
      } satisfies EntryValues)
      setEntries((prev) => prev.map((e) => (e.id === entry.id ? updated : e)))
    } catch (err) {
      toast.error(errorMessage(err, 'Failed to update cell'))
    }
  }


  const handleInlineCommit = async (draft: {
    title?: string
    values?: Record<string, unknown>
  }) => {
    try {
      setInlineRowError(null)
      const created = await createEntry(collection.id, draft)
      setEntries((prev) => [...prev, created])
      // Re-open a fresh inline row (AC2 — support sequential entry creation).
      setInlineRowKey((k) => k + 1)
    } catch (err) {
      setInlineRowError(errorMessage(err, 'Failed to create entry'))
    }
  }

  return (
    <div className="flex flex-1 flex-col overflow-auto px-4 py-6 md:px-12 md:py-12">
      <div className="mx-auto w-full max-w-[960px]">
        <div className="mb-4 flex items-center justify-between gap-3">
          <h1 className="text-2xl font-semibold text-foreground">
            {blockTitle(collection, 'Untitled database')}
          </h1>
          <PropertyEditor
            collectionId={collection.id}
            existingSchema={schema}
            onPropertyAdded={onCollectionUpdated}
          />
        </div>
        <div className="overflow-x-auto rounded-lg border border-border">
          <table
            className="w-full border-collapse text-sm"
            role="table"
            aria-label="Database table view"
          >
            <thead>
              <tr className="border-b border-border bg-muted/30">
                {schema.map((property: Property) => (
                  <th
                    key={property.name}
                    scope="col"
                    className="p-0 text-left text-xs font-medium text-muted-foreground"
                  >
                    <PropertyEditor
                      collectionId={collection.id}
                      existingSchema={schema}
                      onPropertyAdded={onCollectionUpdated}
                      editingProperty={property}
                    />
                  </th>
                ))}
              </tr>
            </thead>
            <tbody>
              {loadingEntries && entries.length === 0 && (
                <tr>
                  <td
                    colSpan={schema.length}
                    className="px-3 py-2 text-xs text-muted-foreground"
                  >
                    Loading entries…
                  </td>
                </tr>
              )}
              {entriesError && (
                <tr>
                  <td
                    colSpan={schema.length}
                    className="px-3 py-2 text-xs text-destructive"
                  >
                    {entriesError}
                  </td>
                </tr>
              )}
              {entries.map((entry) => (
                <tr key={entry.id} className="border-t border-border">
                  {schema.map((property, idx) => (
                    <td key={property.name} className="p-0 align-middle">
                      {idx === 0 ? (
                        <TitleCell entry={entry} />
                      ) : (
                        <CellRenderer
                          property={property}
                          value={readEntryValue(entry, property.name)}
                          onCommit={(v) =>
                            void handleCellCommit(entry, property.name, v)
                          }
                          ariaLabel={`${property.name} for entry ${blockTitle(
                            entry,
                            'Untitled',
                          )}`}
                        />
                      )}
                    </td>
                  ))}
                </tr>
              ))}
              {inlineRowOpen ? (
                <InlineNewRow
                  key={inlineRowKey}
                  schema={schema}
                  onCommit={handleInlineCommit}
                  onCancel={() => {
                    setInlineRowOpen(false)
                    setInlineRowError(null)
                  }}
                  error={inlineRowError}
                />
              ) : (
                <tr>
                  <td
                    colSpan={schema.length}
                    className="px-3 py-2 text-left text-xs text-muted-foreground"
                  >
                    <button
                      type="button"
                      className="rounded px-1 py-0.5 hover:bg-muted hover:text-foreground focus:outline-none focus:ring-2 focus:ring-ring"
                      aria-label="Create new entry"
                      onClick={() => {
                        setInlineRowOpen(true)
                        setInlineRowError(null)
                      }}
                    >
                      + New
                    </button>
                  </td>
                </tr>
              )}
            </tbody>
          </table>
        </div>
      </div>
    </div>
  )
}

function readEntryValue(entry: Block, propertyName: string): unknown {
  const values = entry.properties.values
  if (typeof values !== 'object' || values === null) return undefined
  return (values as Record<string, unknown>)[propertyName]
}

type SchemaParseResult =
  | { kind: 'ok'; value: Property[] }
  | { kind: 'error'; message: string }

/**
 * Runtime-validate a collection block's `properties.schema` field. Returns
 * a typed `Property[]` on success or an error result describing the
 * specific problem. Avoids the `as unknown as` escape hatch that would
 * silently swallow malformed payloads.
 */
function parseSchema(properties: Record<string, unknown>): SchemaParseResult {
  const schema = properties.schema
  if (!Array.isArray(schema)) {
    return { kind: 'error', message: 'schema is not an array' }
  }
  const badIndex = schema.findIndex((entry) => {
    if (typeof entry !== 'object' || entry === null) return true
    const { name, type, semanticTags, decorators, behavioralTags } = entry as Record<
      string,
      unknown
    >
    if (typeof name !== 'string' || typeof type !== 'string') return true
    return (
      isBadTagField(semanticTags) ||
      isBadTagField(decorators) ||
      isBadTagField(behavioralTags)
    )
  })
  if (badIndex !== -1) {
    const entry = schema[badIndex] as Record<string, unknown> | null
    const field = entry
      ? isBadTagField(entry.semanticTags)
        ? 'semanticTags'
        : isBadTagField(entry.decorators)
          ? 'decorators'
          : isBadTagField(entry.behavioralTags)
            ? 'behavioralTags'
            : 'name or type'
      : 'entry'
    return { kind: 'error', message: `entry ${badIndex}: invalid ${field}` }
  }
  return { kind: 'ok', value: schema as Property[] }
}

function isBadTagField(value: unknown): boolean {
  if (value === undefined) return false
  if (!Array.isArray(value)) return true
  return value.some((item) => typeof item !== 'string')
}
