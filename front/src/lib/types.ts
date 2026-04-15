/**
 * Canonical block kinds. The union mirrors the Rust `BlockType` enum
 * (kebab-case serde values) so payloads round-trip with no translation.
 */
export type BlockKind =
  | 'page'
  | 'text'
  | 'heading'
  | 'bullet-list'
  | 'numbered-list'
  | 'toggle-list'
  | 'image'
  | 'video'
  | 'embed'
  | 'code'
  | 'quote'
  | 'divider'
  | 'table'
  | 'callout'
  | 'collection'
  | 'collection-view'

export interface Block {
  id: string
  // Typed as `BlockKind` (not `string`) so the compiler catches typos
  // in `=== 'colleciton'`-style comparisons and forces any future
  // variant to be handled explicitly. Backend payloads that arrive
  // with an unknown value will still deserialize fine — we trust the
  // Rust serde layer to emit only valid kinds.
  type: BlockKind
  parentId: string | null
  sortOrder: number
  version: number
  properties: Record<string, unknown>
  encryptionTier: number
  alive: boolean
  createdBy: string | null
  updatedBy: string | null
  createdAt: string
  updatedAt: string
}

/** Router segment for a block — `database` for collections, `page` otherwise. */
export function blockRouteSegment(block: Pick<Block, 'type'>): 'database' | 'page' {
  return block.type === 'collection' ? 'database' : 'page'
}

/** Full router path for a block, e.g. `/page/abc` or `/database/xyz`. */
export function blockRoutePath(block: Pick<Block, 'id' | 'type'>): string {
  return `/${blockRouteSegment(block)}/${block.id}`
}

/** Typed accessor for `properties.icon` — empty string / non-string → null. */
export function blockIcon(block: Pick<Block, 'properties'>): string | null {
  const icon = block.properties.icon
  return typeof icon === 'string' && icon ? icon : null
}

/** Typed accessor for `properties.cover` — empty string / non-string → null. */
export function blockCover(block: Pick<Block, 'properties'>): string | null {
  const cover = block.properties.cover
  return typeof cover === 'string' && cover ? cover : null
}

/** Typed accessor for `properties.content` — returns `undefined` unless it's an array. */
export function blockContent<T = unknown>(
  block: Pick<Block, 'properties'>,
): T[] | undefined {
  const content = block.properties.content
  return Array.isArray(content) ? (content as T[]) : undefined
}

/**
 * Database (collection block) property types. Kebab-case values mirror
 * the Rust `PropertyType` enum so payloads round-trip with the backend
 * without any translation layer.
 *
 * SINGLE SOURCE OF TRUTH — everything in this module (the union type,
 * the ordered list, the disabled set, the labels) derives from
 * `PROPERTY_TYPE_DEFS` below. Adding a new type is a one-line edit:
 * drop an entry into the array, and the TypeScript union + label map
 * regenerate automatically. This closes the shotgun-surgery gap where
 * we previously had a type, an ALL list, a DISABLED set, and a LABELS
 * map all declaring their own copy of the variants.
 *
 * A future story can reuse the same shape for a codegen bridge
 * (e.g. ts-rs or typeshare) so the Rust enum becomes the single source
 * of truth across both layers.
 */
const PROPERTY_TYPE_DEFS = [
  { id: 'text', label: 'Text', disabled: false },
  { id: 'number', label: 'Number', disabled: false },
  { id: 'date', label: 'Date', disabled: false },
  { id: 'boolean', label: 'Boolean', disabled: false },
  { id: 'select', label: 'Select', disabled: false },
  { id: 'multi-select', label: 'Multi-select', disabled: false },
  { id: 'relation', label: 'Relation', disabled: false },
  { id: 'file', label: 'File', disabled: false },
  { id: 'formula', label: 'Formula', disabled: true },
  { id: 'rollup', label: 'Rollup', disabled: true },
  { id: 'api-embed', label: 'API / Embed', disabled: true },
] as const

export type PropertyType = (typeof PROPERTY_TYPE_DEFS)[number]['id']

export interface Property {
  name: string
  type: PropertyType
}

export const ALL_PROPERTY_TYPES: readonly PropertyType[] = PROPERTY_TYPE_DEFS.map(
  (d) => d.id,
)

export const DISABLED_PROPERTY_TYPES: ReadonlySet<PropertyType> = new Set(
  PROPERTY_TYPE_DEFS.filter((d) => d.disabled).map((d) => d.id),
)

export const PROPERTY_TYPE_LABELS: Record<PropertyType, string> = Object.fromEntries(
  PROPERTY_TYPE_DEFS.map((d) => [d.id, d.label]),
) as Record<PropertyType, string>
