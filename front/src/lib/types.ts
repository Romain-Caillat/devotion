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
  | 'dashboard'
  /** global-query/save-global-views — a saved cross-database query. */
  | 'global-view'
  /** databases/embed-linked-views — a database shown in another page. */
  | 'linked-view'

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

/**
 * Router segment for a block — `database` for collections,
 * `dashboard` for dashboards, `page` otherwise.
 *
 * The switch is exhaustive over `BlockKind` so any new kind added to
 * the union (e.g., a future `'workflow'` or `'view-template'`) MUST
 * be handled here at compile time. The `assertNever` fallthrough
 * surfaces a TypeScript error on unhandled kinds — the alternative
 * (`return 'page'` default) would silently route an unknown kind to
 * `/page/{id}` and 404 on load.
 */
export function blockRouteSegment(
  block: Pick<Block, 'type'>,
): 'database' | 'page' | 'dashboard' | 'view' {
  switch (block.type) {
    case 'collection':
      return 'database'
    case 'dashboard':
      return 'dashboard'
    case 'global-view':
      return 'view'
    case 'page':
    case 'text':
    case 'heading':
    case 'bullet-list':
    case 'numbered-list':
    case 'toggle-list':
    case 'image':
    case 'video':
    case 'embed':
    case 'code':
    case 'quote':
    case 'divider':
    case 'table':
    case 'callout':
    case 'collection-view':
    case 'linked-view':
      return 'page'
    default: {
      // Compile-time exhaustiveness guard: if a new kind is added to
      // BlockKind without a case here, TypeScript flags this assignment.
      const _exhaustive: never = block.type
      void _exhaustive
      return 'page'
    }
  }
}

/** Full router path for a block, e.g. `/page/abc` or `/database/xyz`. */
export function blockRoutePath(block: Pick<Block, 'id' | 'type'>): string {
  return `/${blockRouteSegment(block)}/${block.id}`
}

/**
 * `dashboards/set-home-screen` — the dashboard the app opens on and the
 * home button returns to: the first dashboard the viewer created, in
 * the order the sidebar's Dashboards section lists them, so a
 * dashboard someone else shared never becomes your home while you have
 * one of your own. Falls back to the first visible dashboard. Always
 * resolved against the live page list, so a trashed or revoked
 * dashboard is never the target (no redirect onto a "not found"
 * screen, no redirect loop).
 */
export function findHomeDashboard<T extends Pick<Block, 'type' | 'createdBy'>>(
  pages: readonly T[],
  userId?: string | null,
): T | undefined {
  const dashboards = pages.filter((p) => p.type === 'dashboard')
  return (
    (userId ? dashboards.find((d) => d.createdBy === userId) : undefined) ??
    dashboards[0]
  )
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

/** Page body width. Absent or unknown → `'full'` (the default). */
export type PageWidth = 'normal' | 'full'
export function blockPageWidth(block: Pick<Block, 'properties'>): PageWidth {
  return block.properties.pageWidth === 'normal' ? 'normal' : 'full'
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
  { id: 'formula', label: 'Formula', disabled: false },
  { id: 'rollup', label: 'Rollup', disabled: false },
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
  /**
   * Story 2.10 — Relation property target collection id. Wire-camelCase
   * (`targetCollectionId`). REQUIRED on `relation` properties (validated
   * server-side); MUST be absent on every other type. Read-only from the
   * frontend's perspective: re-targeting a Relation is destroy-and-recreate
   * (Story 2.10 AC7).
   */
  targetCollectionId?: string
  /** `databases/compute-columns` — expression of a `formula` column. */
  formula?: string
  /** `databases/compute-columns` — definition of a `rollup` column. */
  rollup?: RollupConfig
  /** `databases/compute-columns` — footer total shown in the Table view. */
  total?: Aggregate
  /**
   * access/enforce-encryption-tiers — absent for an ordinary column. A
   * protected column holds only envelopes of that level
   * (`lib/crypto/values.ts`); the server refuses a clear value there.
   */
  protection?: 'secret' | 'yubikey'
}

/**
 * `databases/compute-columns` — how a list of values collapses into one.
 * Mirrors the Rust `Aggregate` enum (snake_case on the wire). Used by
 * rollups (over the linked entries) and footer totals (over the rows).
 */
const AGGREGATE_DEFS = [
  { id: 'count', label: 'Count all', needsProperty: false },
  { id: 'count_values', label: 'Count values', needsProperty: true },
  { id: 'count_empty', label: 'Count empty', needsProperty: true },
  { id: 'count_checked', label: 'Count checked', needsProperty: true },
  { id: 'count_unchecked', label: 'Count unchecked', needsProperty: true },
  { id: 'sum', label: 'Sum', needsProperty: true },
  { id: 'average', label: 'Average', needsProperty: true },
  { id: 'min', label: 'Min', needsProperty: true },
  { id: 'max', label: 'Max', needsProperty: true },
] as const

export type Aggregate = (typeof AGGREGATE_DEFS)[number]['id']

export const ALL_AGGREGATES: readonly Aggregate[] = AGGREGATE_DEFS.map((d) => d.id)

export const AGGREGATE_LABELS: Record<Aggregate, string> = Object.fromEntries(
  AGGREGATE_DEFS.map((d) => [d.id, d.label]),
) as Record<Aggregate, string>

/** `false` only for the plain entry count, which reads no column. */
export function aggregateNeedsProperty(a: Aggregate): boolean {
  return AGGREGATE_DEFS.find((d) => d.id === a)?.needsProperty ?? true
}

/**
 * `databases/compute-columns` — a rollup aggregates the entries of
 * `sourceCollectionId` whose relation column `relationProperty` points
 * at the entry being displayed.
 */
export interface RollupConfig {
  sourceCollectionId: string
  relationProperty: string
  targetProperty?: string
  function: Aggregate
}

/** Formula and rollup values are computed by the server, never edited. */
export function isComputedType(t: PropertyType): boolean {
  return t === 'formula' || t === 'rollup'
}

/** A computed cell that failed carries `{ error: "…" }` instead of a value. */
export function computedError(value: unknown): string | null {
  if (typeof value !== 'object' || value === null || Array.isArray(value)) return null
  const e = (value as Record<string, unknown>).error
  return typeof e === 'string' ? e : null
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
  // Computed columns: any scalar result, compared by the server.
  formula: ['equals', 'not_equals', 'contains', 'not_contains', 'gt', 'gte', 'lt', 'lte', 'is_empty', 'is_not_empty'],
  rollup: ['equals', 'not_equals', 'contains', 'not_contains', 'gt', 'gte', 'lt', 'lte', 'is_empty', 'is_not_empty'],
  // Disabled type — never filterable (schema creation blocks it).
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
  /** `databases/manage-named-views` — columns this view hides. The
   *  title column is never hidden. */
  hiddenProperties: string[]
  /** polish-columns — Kanban columns (Select option ids) this view
   *  hides. */
  hiddenOptions: string[]
}

export function emptyViewConfig(): ViewConfig {
  return {
    viewType: 'table',
    filters: [],
    sorts: [],
    groupBy: null,
    hiddenProperties: [],
    hiddenOptions: [],
  }
}

/** Label of each presentation, also the default name of a new view. */
export const VIEW_TYPE_LABELS: Record<ViewType, string> = {
  table: 'Table',
  kanban: 'Kanban',
  calendar: 'Calendar',
  gallery: 'Gallery',
  timeline: 'Timeline',
}

/** Display name of a view block (`properties.name`), falling back to
 *  its presentation's label. */
export function viewName(view: Block): string {
  const raw = view.properties.name
  if (typeof raw === 'string' && raw.trim()) return raw
  return VIEW_TYPE_LABELS[parseViewConfig(view.properties).viewType]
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
 * `databases/manage-named-views` — id of the view the collection
 * remembers as open (`properties.activeViewId`), or `null`. The caller
 * checks it against the current view list: a view deleted since falls
 * back to the first one.
 */
export function parseActiveViewId(properties: Record<string, unknown>): string | null {
  const raw = properties.activeViewId
  return typeof raw === 'string' && raw ? raw : null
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

  const hiddenRaw = properties.hiddenProperties
  const hiddenProperties: string[] = Array.isArray(hiddenRaw)
    ? hiddenRaw.filter((h): h is string => typeof h === 'string')
    : []

  const hiddenOptionsRaw = properties.hiddenOptions
  const hiddenOptions: string[] = Array.isArray(hiddenOptionsRaw)
    ? hiddenOptionsRaw.filter((h): h is string => typeof h === 'string')
    : []

  return { viewType, filters, sorts, groupBy, hiddenProperties, hiddenOptions }
}

/**
 * Story 3.2 — widget kinds. Mirrors the Rust `WidgetType` enum
 * (kebab-case serde values) so payloads round-trip with no
 * translation. SINGLE SOURCE OF TRUTH — the union, the ordered list,
 * the labels and the descriptions all derive from `WIDGET_TYPE_DEFS`
 * (mirrors the `PROPERTY_TYPE_DEFS` precedent earlier in this file).
 */
const WIDGET_TYPE_DEFS = [
  {
    id: 'list',
    label: 'List',
    description: 'Scrollable list of database entries',
  },
  {
    id: 'metrics',
    label: 'Metrics',
    description: 'Aggregate count or sum from a database',
  },
  {
    id: 'calendar',
    label: 'Calendar',
    description: 'Compact month view of date-tagged entries',
  },
  {
    id: 'text',
    label: 'Text',
    description: 'Free-form markdown note',
  },
] as const

export type WidgetType = (typeof WIDGET_TYPE_DEFS)[number]['id']

export const ALL_WIDGET_TYPES: readonly WidgetType[] = WIDGET_TYPE_DEFS.map(
  (d) => d.id,
)

export const WIDGET_TYPE_LABELS: Record<WidgetType, string> = Object.fromEntries(
  WIDGET_TYPE_DEFS.map((d) => [d.id, d.label]),
) as Record<WidgetType, string>

export const WIDGET_TYPE_DESCRIPTIONS: Record<WidgetType, string> = Object.fromEntries(
  WIDGET_TYPE_DEFS.map((d) => [d.id, d.description]),
) as Record<WidgetType, string>

/**
 * Story 3.2 + 3.3 — one entry inside a Dashboard's `properties.layout`.
 * The wire shape is camelCase and matches the Rust `WidgetLayoutEntry`
 * struct verbatim (`type` field on the wire is the renamed
 * `widget_type` Rust field).
 *
 * Geometry fields (`x`, `y`, `w`, `h`) carry per-type defaults seeded
 * by `default_for(...)` in the shared crate (Metrics 1×2, Calendar 4×4,
 * List 2×3, Text 2×2). Story 3.4 will let the user override via
 * drag/resize.
 *
 * `config` is the per-type opaque bag — `parseTextConfig` /
 * `parseMetricsConfig` / `parseCalendarConfig` are the typed accessors
 * for each kind (graceful-degradation posture matching
 * `parseDashboardLayout`'s).
 */
export interface WidgetLayoutEntry {
  id: string
  type: WidgetType
  /**
   * `null` for Text widgets, UUID string for List/Metrics/Calendar.
   * The validation rule lives server-side
   * (`widget_service::validate_new_widget`).
   */
  dataSourceId: string | null
  x: number
  y: number
  w: number
  h: number
  /**
   * Story 3.3 — per-type opaque config bag. Rules (server-validated):
   * - text     → `{ markdown: string }`
   * - list     → `{}`
   * - metrics  → `{ aggregate: 'count'|'sum'|'avg'|'min'|'max'; property: string | null }`
   * - calendar → `{ dateProperty: string | null }`
   *
   * Use `parseTextConfig` / `parseMetricsConfig` / `parseCalendarConfig`
   * rather than direct casts — they default gracefully on shape drift
   * (mirror of `parseViewConfig`).
   */
  config: Record<string, unknown>
}

/** Story 3.3 — Metrics aggregate union. Mirrors widget_service's allowed set. */
export type MetricsAggregate = 'count' | 'sum' | 'avg' | 'min' | 'max'
const METRICS_AGGREGATES: readonly MetricsAggregate[] = [
  'count',
  'sum',
  'avg',
  'min',
  'max',
]

/**
 * Story 3.2 + 3.3 — typed accessor for a Dashboard's
 * `properties.layout`. Malformed entries are FILTERED OUT (per-entry,
 * not whole-array) so a stale row never crashes the dashboard. Same
 * graceful-degradation posture as `parseViewConfig`.
 *
 * `config` is required at the wire level (server-side default seeds it
 * to `{}`) but Story 3.2 rows on disk lack the field — we coerce a
 * missing / non-object `config` to `{}` rather than dropping the entry,
 * so the user never loses a Story 3.2 widget after upgrading.
 */
export function parseDashboardLayout(
  properties: Record<string, unknown>,
): WidgetLayoutEntry[] {
  const raw = properties.layout
  if (!Array.isArray(raw)) return []
  const out: WidgetLayoutEntry[] = []
  for (const e of raw) {
    if (typeof e !== 'object' || e === null) continue
    const o = e as Record<string, unknown>
    if (
      typeof o.id !== 'string' ||
      typeof o.type !== 'string' ||
      !(ALL_WIDGET_TYPES as readonly string[]).includes(o.type) ||
      (o.dataSourceId !== null && typeof o.dataSourceId !== 'string') ||
      typeof o.x !== 'number' ||
      typeof o.y !== 'number' ||
      typeof o.w !== 'number' ||
      typeof o.h !== 'number'
    ) {
      continue
    }
    // Coerce missing / non-object config to `{}` so legacy 3.2 rows
    // (no `config` field on the wire) keep round-tripping cleanly.
    const config =
      typeof o.config === 'object' && o.config !== null && !Array.isArray(o.config)
        ? (o.config as Record<string, unknown>)
        : {}
    out.push({
      id: o.id,
      type: o.type as WidgetType,
      dataSourceId: o.dataSourceId as string | null,
      x: o.x,
      y: o.y,
      w: o.w,
      h: o.h,
      config,
    })
  }
  return out
}

/**
 * Story 3.3 — typed accessor for a Text widget's config. Returns
 * `{ markdown: '' }` on shape drift (graceful degradation).
 */
export function parseTextConfig(config: unknown): { markdown: string } {
  if (typeof config !== 'object' || config === null) return { markdown: '' }
  const c = config as Record<string, unknown>
  return { markdown: typeof c.markdown === 'string' ? c.markdown : '' }
}

/**
 * Story 3.3 — typed accessor for a Metrics widget's config. Defaults
 * to `{ aggregate: 'count', property: null }` on shape drift.
 */
export function parseMetricsConfig(config: unknown): {
  aggregate: MetricsAggregate
  property: string | null
} {
  if (typeof config !== 'object' || config === null) {
    return { aggregate: 'count', property: null }
  }
  const c = config as Record<string, unknown>
  const aggregate: MetricsAggregate = METRICS_AGGREGATES.includes(
    c.aggregate as MetricsAggregate,
  )
    ? (c.aggregate as MetricsAggregate)
    : 'count'
  const property: string | null =
    typeof c.property === 'string' && c.property.length > 0 ? c.property : null
  // count + property is invalid server-side; coerce to null defensively
  // so a stale row never tries to aggregate by a phantom column.
  if (aggregate === 'count') return { aggregate, property: null }
  return { aggregate, property }
}

/**
 * Story 3.3 — typed accessor for a Calendar widget's config. Defaults
 * to `{ dateProperty: null }` on shape drift (auto-pick path).
 */
export function parseCalendarConfig(config: unknown): { dateProperty: string | null } {
  if (typeof config !== 'object' || config === null) return { dateProperty: null }
  const c = config as Record<string, unknown>
  return {
    dateProperty:
      typeof c.dateProperty === 'string' && c.dateProperty.length > 0
        ? c.dateProperty
        : null,
  }
}

// =====================================================================
// Story 4.3 — Permission types (mirror of the backend wire shape).
// =====================================================================

/**
 * Relation hierarchy mirroring the backend `Relation` enum. Comparisons
 * use the array index — `RELATION_LEVELS.indexOf('owner') > .indexOf('viewer')`.
 */
export const RELATION_LEVELS = ['viewer', 'commenter', 'editor', 'admin', 'owner'] as const
export type Relation = (typeof RELATION_LEVELS)[number]

/** `'none'` is the "no access at all" arm of `effectiveRoleOnBlock`. */
export type EffectiveRole = Relation | 'none'

export type PermissionSubjectType = 'user' | 'group'

/**
 * Direct-attached permission tuple as returned by GraphQL
 * `permissionsByObject` and the REST `GET /api/permissions/by-object/{id}`.
 */
export interface PermissionTuple {
  id: string
  relation: Relation
  subjectType: PermissionSubjectType
  subjectId: string
  /** Server-resolved label — user email or group name (falls back to UUID). */
  subjectLabel: string
  grantedBy: string | null
  createdAt: string
}

/**
 * Story 4.4 — an active guest sharing link, as returned by
 * `GET /api/share-tokens/by-object/{id}`. The raw token is NEVER
 * surfaced (it exists only as a hash server-side) — the list shows
 * metadata + a Revoke affordance only.
 */
export interface ShareLink {
  id: string
  scopedBlocks: string[]
  expiresAt: string
  createdAt: string
  lastUsedAt: string | null
}

/**
 * Story 4.4 — the anchor + scope of the current guest session, from
 * the GraphQL `shareTokenContext` query. Drives `<GuestView>`'s
 * dispatch to the right read-only view.
 */
export interface ShareTokenContext {
  objectId: string
  blockType: BlockKind
  scopedBlocks: string[]
  expiresAt: string
}

/** Compare relations by hierarchy. Returns true when `a >= b`. */
export function relationAtLeast(a: Relation, b: Relation): boolean {
  return RELATION_LEVELS.indexOf(a) >= RELATION_LEVELS.indexOf(b)
}

/** Same as `relationAtLeast` but tolerates `'none'` on either side. */
export function effectiveAtLeast(role: EffectiveRole, threshold: Relation): boolean {
  if (role === 'none') return false
  return relationAtLeast(role, threshold)
}
