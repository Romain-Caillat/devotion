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
 *
 * Story 2.5: `options` carries the option list for Select properties.
 * Omitted on non-Select properties and on Select properties without
 * declared options.
 */
export interface Property {
  name: string
  type: PropertyType
  semanticTags?: SemanticTag[]
  decorators?: Decorator[]
  behavioralTags?: BehavioralTag[]
  options?: SelectOption[]
}

/**
 * Story 2.5 — closed colour palette token for Select options. Mirrors
 * the Rust `OptionColor` enum. Adding a new colour is a one-line change
 * here + a matching Rust addition.
 */
export const OPTION_COLORS = [
  'gray',
  'red',
  'orange',
  'yellow',
  'green',
  'blue',
  'purple',
  'pink',
] as const
export type OptionColor = (typeof OPTION_COLORS)[number]

/**
 * Story 2.5 — one entry in a Select property's option list. The `id`
 * is a client-minted UUID v4, stable across renames. Cell values are
 * stored by `name`, so renaming cascades across every entry that
 * stores the old name.
 */
export interface SelectOption {
  id: string
  name: string
  color?: OptionColor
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

/**
 * Story 2.4: filter operators, mirror of the Rust
 * `devotion_shared::models::view::FilterOperator` enum. Wire format is
 * snake_case to match the serde rename.
 *
 * Single source of truth — everything below (the union type, the
 * labels map, the takes-value predicate) derives from
 * `FILTER_OPERATOR_DEFS`.
 */
export const FILTER_OPERATOR_DEFS = [
  { id: 'equals', label: 'Equals', takesValue: true },
  { id: 'not_equals', label: 'Does not equal', takesValue: true },
  { id: 'contains', label: 'Contains', takesValue: true },
  { id: 'not_contains', label: 'Does not contain', takesValue: true },
  { id: 'starts_with', label: 'Starts with', takesValue: true },
  { id: 'ends_with', label: 'Ends with', takesValue: true },
  { id: 'gt', label: 'Greater than', takesValue: true },
  { id: 'gte', label: '≥', takesValue: true },
  { id: 'lt', label: 'Less than', takesValue: true },
  { id: 'lte', label: '≤', takesValue: true },
  { id: 'before', label: 'Before', takesValue: true },
  { id: 'after', label: 'After', takesValue: true },
  { id: 'on_or_before', label: 'On or before', takesValue: true },
  { id: 'on_or_after', label: 'On or after', takesValue: true },
  { id: 'is_empty', label: 'Is empty', takesValue: false },
  { id: 'is_not_empty', label: 'Is not empty', takesValue: false },
  { id: 'contains_any', label: 'Contains any of', takesValue: true },
  { id: 'contains_all', label: 'Contains all of', takesValue: true },
] as const

export type FilterOperator = (typeof FILTER_OPERATOR_DEFS)[number]['id']

export const FILTER_OPERATOR_LABELS: Record<FilterOperator, string> = Object.fromEntries(
  FILTER_OPERATOR_DEFS.map((d) => [d.id, d.label]),
) as Record<FilterOperator, string>

export function operatorTakesValue(op: FilterOperator): boolean {
  return FILTER_OPERATOR_DEFS.find((d) => d.id === op)?.takesValue ?? true
}

/**
 * Per-type operator allow-list — mirrors the Rust
 * `OPERATOR_TYPE_MATRIX`. Keep in sync manually; a future codegen
 * story can derive both from one source.
 */
export const OPERATORS_BY_TYPE: Record<PropertyType, readonly FilterOperator[]> = {
  text: [
    'equals',
    'not_equals',
    'contains',
    'not_contains',
    'starts_with',
    'ends_with',
    'is_empty',
    'is_not_empty',
  ],
  number: ['equals', 'not_equals', 'gt', 'gte', 'lt', 'lte', 'is_empty', 'is_not_empty'],
  date: [
    'equals',
    'not_equals',
    'before',
    'after',
    'on_or_before',
    'on_or_after',
    'is_empty',
    'is_not_empty',
  ],
  boolean: ['equals', 'not_equals', 'is_empty', 'is_not_empty'],
  select: ['equals', 'not_equals', 'is_empty', 'is_not_empty'],
  'multi-select': ['contains_any', 'contains_all', 'is_empty', 'is_not_empty'],
  relation: ['equals', 'not_equals', 'is_empty', 'is_not_empty'],
  file: ['equals', 'not_equals', 'is_empty', 'is_not_empty'],
  // Disabled types — never filterable (schema creation blocks them).
  formula: [],
  rollup: [],
  'api-embed': [],
}

/** True when a property type supports at least one filter operator. */
export function isFilterableType(t: PropertyType): boolean {
  return OPERATORS_BY_TYPE[t].length > 0
}

export interface Filter {
  property: string
  operator: FilterOperator
  value?: unknown
}

export type SortDirection = 'asc' | 'desc'

export interface Sort {
  property: string
  direction: SortDirection
}

/**
 * Dispatcher stored on the view block's `properties.viewType`.
 * Story 2.5 introduced `kanban`; Story 2.6 added `calendar`;
 * Story 2.7 added `gallery`; Story 2.8 added `timeline`. All five
 * variants are now live.
 */
export const ALL_VIEW_TYPES = ['table', 'kanban', 'calendar', 'gallery', 'timeline'] as const
export type ViewType = (typeof ALL_VIEW_TYPES)[number]

/**
 * Story 2.4: complete view configuration. `filters`/`sorts` are
 * always arrays on the TS side (never `undefined`); the wire format
 * still omits them when empty — `listFilteredCollectionEntries` /
 * `updateViewConfig` handle the serialization.
 *
 * Story 2.5: `viewType` extends the config; `emptyViewConfig()`
 * defaults to `'table'` for backward-compat.
 */
export interface ViewConfig {
  viewType: ViewType
  filters: Filter[]
  sorts: Sort[]
  groupBy: string | null
}

export function emptyViewConfig(): ViewConfig {
  return { viewType: 'table', filters: [], sorts: [], groupBy: null }
}

/**
 * Parse a view block's `properties` JSONB into a typed `ViewConfig`.
 * Missing keys → empty defaults. Malformed shapes are coerced to
 * safe empty defaults so the UI never crashes on stale data.
 *
 * Story 2.5: reads `viewType` (camelCase, canonical) with a legacy
 * fallback on `view_type` (snake_case, pre-migration). Unknown values
 * clamp to `'table'` so a stale row never breaks the dispatch layer.
 */
/**
 * Story 2.9 — read the active view tab from the parent collection's
 * `properties.activeViewType`. Missing / malformed → `'table'` (the
 * graceful-degradation default, matching `parseViewConfig`'s clamp
 * rule and Story 2.5's wire discipline).
 *
 * Used by `DatabaseView` to decide which `<TableView/KanbanView/...>`
 * to dispatch on first paint, before any user interaction with the
 * `<ViewSwitcher>` tabs.
 */
export function parseActiveViewType(properties: Record<string, unknown>): ViewType {
  const raw = properties.activeViewType
  return typeof raw === 'string' && (ALL_VIEW_TYPES as readonly string[]).includes(raw)
    ? (raw as ViewType)
    : 'table'
}

export function parseViewConfig(properties: Record<string, unknown>): ViewConfig {
  const filtersRaw = properties.filters
  const sortsRaw = properties.sorts
  const groupByRaw = properties.groupBy
  const viewTypeRaw = properties.viewType ?? properties.view_type

  const filters: Filter[] = Array.isArray(filtersRaw)
    ? filtersRaw.filter(
        (f): f is Filter =>
          typeof f === 'object' &&
          f !== null &&
          typeof (f as Filter).property === 'string' &&
          typeof (f as Filter).operator === 'string',
      )
    : []
  const sorts: Sort[] = Array.isArray(sortsRaw)
    ? sortsRaw.filter(
        (s): s is Sort =>
          typeof s === 'object' &&
          s !== null &&
          typeof (s as Sort).property === 'string' &&
          ((s as Sort).direction === 'asc' || (s as Sort).direction === 'desc'),
      )
    : []
  const groupBy = typeof groupByRaw === 'string' && groupByRaw ? groupByRaw : null
  const viewType: ViewType =
    typeof viewTypeRaw === 'string' && (ALL_VIEW_TYPES as readonly string[]).includes(viewTypeRaw)
      ? (viewTypeRaw as ViewType)
      : 'table'

  return { viewType, filters, sorts, groupBy }
}
