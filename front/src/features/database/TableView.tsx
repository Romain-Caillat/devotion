import { useMemo } from 'react'
import { PropertyEditor } from './PropertyEditor'
import type { Block, Property } from '@/lib/types'
import { blockTitle } from '@/lib/utils'

interface TableViewProps {
  collection: Block
  onCollectionUpdated: (block: Block) => void
}

/**
 * Initial Table view shell for Story 2.1.
 *
 * Renders the collection schema as columns plus a single placeholder
 * "+ New" row. Inline entry creation arrives in Story 2.3 — clicking the
 * placeholder is intentionally a no-op for now.
 *
 * Schema parsing is runtime-validated: a collection block whose
 * `properties.schema` is missing or not an array surfaces an error UI
 * rather than silently rendering an empty table (which would mask a real
 * backend regression).
 */
export function TableView({ collection, onCollectionUpdated }: TableViewProps) {
  const schemaResult = useMemo(() => parseSchema(collection.properties), [collection.properties])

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

  return (
    <div className="flex flex-1 flex-col overflow-auto px-4 py-6 md:px-12 md:py-12">
      <div className="mx-auto w-full max-w-[960px]">
        <div className="mb-4 flex items-center justify-between gap-3">
          <h1 className="text-2xl font-semibold text-foreground">
            {blockTitle(collection, 'Untitled database')}
          </h1>
          {/*
            "+ Add property" lives in a toolbar above the table, not
            inside a <th> — interactive controls inside header cells are
            an a11y anti-pattern (screen readers double-announce them as
            both column headers and buttons).
          */}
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
                    // tabIndex={0} so column headers are reachable via
                    // sequential keyboard navigation (AC7 "table is
                    // keyboard-navigable"). Native <th> elements are not
                    // focusable by default.
                    tabIndex={0}
                    className="px-3 py-2 text-left text-xs font-medium text-muted-foreground focus:outline-none focus:ring-1 focus:ring-ring"
                  >
                    {property.name}
                  </th>
                ))}
              </tr>
            </thead>
            <tbody>
              <tr>
                <td
                  colSpan={schema.length}
                  className="px-3 py-2 text-left text-xs text-muted-foreground"
                >
                  <button
                    type="button"
                    className="rounded px-1 py-0.5 hover:bg-muted hover:text-foreground"
                    title="Coming in Story 2.3"
                    onClick={() => {
                      /* Story 2.3 will wire up inline entry creation */
                    }}
                  >
                    + New
                  </button>
                </td>
              </tr>
            </tbody>
          </table>
        </div>
      </div>
    </div>
  )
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
    const { name, type } = entry as { name?: unknown; type?: unknown }
    return typeof name !== 'string' || typeof type !== 'string'
  })
  if (badIndex !== -1) {
    return { kind: 'error', message: `entry ${badIndex} is not a {name, type} object` }
  }
  return { kind: 'ok', value: schema as Property[] }
}
