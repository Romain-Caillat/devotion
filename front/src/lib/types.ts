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

export const ALL_PROPERTY_TYPES: readonly PropertyType[] = PROPERTY_TYPE_DEFS.map(
  (d) => d.id,
)

export const DISABLED_PROPERTY_TYPES: ReadonlySet<PropertyType> = new Set(
  PROPERTY_TYPE_DEFS.filter((d) => d.disabled).map((d) => d.id),
)

export const PROPERTY_TYPE_LABELS: Record<PropertyType, string> = Object.fromEntries(
  PROPERTY_TYPE_DEFS.map((d) => [d.id, d.label]),
) as Record<PropertyType, string>

/**
 * Semantic tags mirror `devotion_shared::models::property::SemanticTag`.
 * Story 2.2 surfaces these in the PropertyEditor's Advanced section so
 * the user can annotate which column drives which cross-database query
 * (global calendar, transversal views, LLM retrieval).
 *
 * Single source of truth: the `*_DEFS` array below. Adding a new tag is
 * a one-line change — the union type, the ordered list, the label map,
 * and the description map all regenerate automatically.
 */
const SEMANTIC_TAG_DEFS = [
  {
    id: 'is-deadline',
    label: 'Deadline',
    description: 'Date properties that appear in the global calendar',
  },
  {
    id: 'is-event',
    label: 'Event',
    description: 'Calendar events aggregated in transversal views',
  },
  {
    id: 'is-location',
    label: 'Location',
    description: 'Addresses and places for geospatial queries',
  },
  {
    id: 'is-amount',
    label: 'Amount',
    description: 'Monetary values — aggregated across databases',
  },
  {
    id: 'is-person',
    label: 'Person',
    description: 'People / relation targets for CRM-style queries',
  },
  {
    id: 'is-status',
    label: 'Status',
    description: 'Workflow status values (paid, overdue, pending...)',
  },
] as const

export type SemanticTag = (typeof SEMANTIC_TAG_DEFS)[number]['id']

export const ALL_SEMANTIC_TAGS: readonly SemanticTag[] = SEMANTIC_TAG_DEFS.map(
  (d) => d.id,
)

export const SEMANTIC_TAG_LABELS: Record<SemanticTag, string> = Object.fromEntries(
  SEMANTIC_TAG_DEFS.map((d) => [d.id, d.label]),
) as Record<SemanticTag, string>

export const SEMANTIC_TAG_DESCRIPTIONS: Record<SemanticTag, string> = Object.fromEntries(
  SEMANTIC_TAG_DEFS.map((d) => [d.id, d.description]),
) as Record<SemanticTag, string>

/**
 * Decorators mirror `devotion_shared::models::property::Decorator`.
 *
 * Story 2.2 persists the labels but does NOT yet enforce them at
 * runtime — the encryption pipeline (zero-knowledge / encrypted-*) is
 * Epic 4, workflow is Epic 8, auto-captured is Epic 7.
 */
const DECORATOR_DEFS = [
  {
    id: 'zero-knowledge',
    label: 'Zero-knowledge',
    description: 'Client-side encrypted — the server cannot read this column',
  },
  {
    id: 'encrypted-server',
    label: 'Server-encrypted',
    description: 'Encrypted on the server with an audit log on every access',
  },
  {
    id: 'encrypted-rest',
    label: 'Encrypted at rest',
    description: 'Encrypted by the database storage layer',
  },
  {
    id: 'workflow',
    label: 'Workflow',
    description: 'Changes trigger automation workflows',
  },
  {
    id: 'auto-captured',
    label: 'Auto-captured',
    description: 'Filled automatically by the capture pipeline',
  },
] as const

export type Decorator = (typeof DECORATOR_DEFS)[number]['id']

export const ALL_DECORATORS: readonly Decorator[] = DECORATOR_DEFS.map((d) => d.id)

export const DECORATOR_LABELS: Record<Decorator, string> = Object.fromEntries(
  DECORATOR_DEFS.map((d) => [d.id, d.label]),
) as Record<Decorator, string>

export const DECORATOR_DESCRIPTIONS: Record<Decorator, string> = Object.fromEntries(
  DECORATOR_DEFS.map((d) => [d.id, d.description]),
) as Record<Decorator, string>

/**
 * Behavioral tags mirror `devotion_shared::models::property::BehavioralTag`.
 * The architecture doc calls these `tags`; we rename to `behavioralTags`
 * at the implementation layer to disambiguate from semantic tags.
 *
 * Story 2.2 persists the labels; runtime enforcement is deferred:
 *   - `required` blocks empty entries only once Story 2.3 lands entry values
 *   - `indexed` drives the Epic 5 semantic index
 *   - `shared` drives the Epic 4 Zanzibar grants
 *   - `deprecated` is a display hint for a future polish story
 */
const BEHAVIORAL_TAG_DEFS = [
  {
    id: 'required',
    label: 'Required',
    description: 'Cannot be empty on an entry',
  },
  {
    id: 'indexed',
    label: 'Indexed',
    description: 'Fast to search and filter',
  },
  {
    id: 'shared',
    label: 'Shared',
    description: 'Visible to the household group by default',
  },
  {
    id: 'deprecated',
    label: 'Deprecated',
    description: 'Legacy — hidden from new entries',
  },
] as const

export type BehavioralTag = (typeof BEHAVIORAL_TAG_DEFS)[number]['id']

export const ALL_BEHAVIORAL_TAGS: readonly BehavioralTag[] = BEHAVIORAL_TAG_DEFS.map(
  (d) => d.id,
)

export const BEHAVIORAL_TAG_LABELS: Record<BehavioralTag, string> = Object.fromEntries(
  BEHAVIORAL_TAG_DEFS.map((d) => [d.id, d.label]),
) as Record<BehavioralTag, string>

export const BEHAVIORAL_TAG_DESCRIPTIONS: Record<BehavioralTag, string> =
  Object.fromEntries(
    BEHAVIORAL_TAG_DEFS.map((d) => [d.id, d.description]),
  ) as Record<BehavioralTag, string>

/**
 * Database property column. The three tag fields are optional on the
 * TypeScript side because the backend omits empty arrays from the wire
 * format (Rust-side `skip_serializing_if = "Vec::is_empty"`), so a
 * property stored without tags arrives with those keys simply absent.
 * Runtime-validate via `parseSchema` in TableView before trusting the
 * shape.
 */
export interface Property {
  name: string
  type: PropertyType
  semanticTags?: SemanticTag[]
  decorators?: Decorator[]
  behavioralTags?: BehavioralTag[]
}

/**
 * Story 2.3: per-property entry values. Keys are canonical property
 * names (the exact casing the user created the property with); values
 * are shaped per the property's declared `PropertyType`.
 *
 * Typed as `Record<string, unknown>` rather than a discriminated union
 * so reads don't force a cast per cell — the per-cell shape is enforced
 * at the `CellRenderer` dispatch site, not here.
 */
export type EntryValues = Record<string, unknown>

/**
 * Story 2.3: shape of a database entry's `properties` JSONB.
 * `values` is optional because the backend omits the key when empty
 * (bit-identical to a regular page with only a title).
 */
export interface EntryProperties {
  title: string
  values?: EntryValues
}
