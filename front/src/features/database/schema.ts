import type { Property } from '@/lib/types'

/**
 * Story 2.5 — parseSchema extracted from TableView so both Table and
 * Kanban views share one implementation. Behaviour is unchanged from
 * the Story 2.4 inlined version; callers get the same error shape.
 */
export type SchemaParseResult =
  | { kind: 'ok'; value: Property[] }
  | { kind: 'error'; message: string }

export function parseSchema(properties: Record<string, unknown>): SchemaParseResult {
  const schema = properties.schema
  if (!Array.isArray(schema)) {
    return { kind: 'error', message: 'schema is not an array' }
  }
  const badIndex = schema.findIndex((entry) => {
    if (typeof entry !== 'object' || entry === null) return true
    const { name, type, semanticTags, decorators, behavioralTags, options } = entry as Record<
      string,
      unknown
    >
    if (typeof name !== 'string' || typeof type !== 'string') return true
    return (
      isBadTagField(semanticTags) ||
      isBadTagField(decorators) ||
      isBadTagField(behavioralTags) ||
      isBadOptionsField(options)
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
            : isBadOptionsField(entry.options)
              ? 'options'
              : 'name or type'
      : 'entry'
    return { kind: 'error', message: `entry ${badIndex}: invalid ${field}` }
  }
  return { kind: 'ok', value: schema as Property[] }
}

/**
 * `databases/compute-columns` — the databases this schema's rollups
 * read. A change to one of their entries changes our computed values,
 * so views refetch on realtime events coming from them too.
 */
export function rollupSourceIds(schema: readonly Property[]): ReadonlySet<string> {
  const out = new Set<string>()
  for (const p of schema) {
    if (p.type === 'rollup' && p.rollup?.sourceCollectionId) {
      out.add(p.rollup.sourceCollectionId)
    }
  }
  return out
}

function isBadTagField(value: unknown): boolean {
  if (value === undefined) return false
  if (!Array.isArray(value)) return true
  return value.some((item) => typeof item !== 'string')
}

function isBadOptionsField(value: unknown): boolean {
  if (value === undefined) return false
  if (!Array.isArray(value)) return true
  return value.some((item) => {
    if (typeof item !== 'object' || item === null) return true
    const { id, name } = item as Record<string, unknown>
    return typeof id !== 'string' || typeof name !== 'string'
  })
}
