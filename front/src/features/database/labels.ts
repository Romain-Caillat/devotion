import { i18n } from '@/i18n'
import {
  parseViewConfig,
  type Aggregate,
  type BehavioralTag,
  type Block,
  type Decorator,
  type FilterOperator,
  type PropertyType,
  type SemanticTag,
  type ViewType,
} from '@/lib/types'

/**
 * platform/translate-the-interface — the displayed names of the
 * database vocabulary (property types, tags, totals, filter operators,
 * presentations), in the language on screen.
 *
 * The `*_LABELS` maps in `lib/types.ts` stay the English reference for
 * code that has not moved yet; screens read these helpers instead.
 * Each map lists literal keys so a missing translation fails `tsc`.
 * Plain functions read the language at call time: a component calling
 * them must also call `useTranslation` to re-render on a switch.
 */

const t = i18n.t.bind(i18n)

const PROPERTY_TYPE_KEYS = {
  text: 'database:propertyType.text',
  number: 'database:propertyType.number',
  date: 'database:propertyType.date',
  boolean: 'database:propertyType.boolean',
  select: 'database:propertyType.select',
  'multi-select': 'database:propertyType.multiSelect',
  relation: 'database:propertyType.relation',
  file: 'database:propertyType.file',
  formula: 'database:propertyType.formula',
  rollup: 'database:propertyType.rollup',
  'api-embed': 'database:propertyType.apiEmbed',
} as const satisfies Record<PropertyType, string>

export function propertyTypeLabel(type: PropertyType): string {
  const key = PROPERTY_TYPE_KEYS[type]
  return key ? t(key) : type
}

const SEMANTIC_TAG_KEYS = {
  'is-deadline': 'deadline',
  'is-event': 'event',
  'is-location': 'location',
  'is-amount': 'amount',
  'is-person': 'person',
  'is-status': 'status',
} as const satisfies Record<SemanticTag, string>

const DECORATOR_KEYS = {
  'zero-knowledge': 'zeroKnowledge',
  'encrypted-server': 'encryptedServer',
  'encrypted-rest': 'encryptedRest',
  workflow: 'workflow',
  'auto-captured': 'autoCaptured',
} as const satisfies Record<Decorator, string>

const BEHAVIORAL_TAG_KEYS = {
  required: 'required',
  indexed: 'indexed',
  shared: 'shared',
  deprecated: 'deprecated',
} as const satisfies Record<BehavioralTag, string>

export function semanticTagLabel(tag: SemanticTag): string {
  const k = SEMANTIC_TAG_KEYS[tag]
  return k ? t(`database:semanticTag.${k}.label`) : tag
}

/** Label and description maps for one tag family, in the language on screen. */
export function semanticTagTexts(): {
  labels: Record<SemanticTag, string>
  descriptions: Record<SemanticTag, string>
} {
  return textsFor(SEMANTIC_TAG_KEYS, (k) => [
    t(`database:semanticTag.${k}.label`),
    t(`database:semanticTag.${k}.description`),
  ])
}

export function decoratorTexts(): {
  labels: Record<Decorator, string>
  descriptions: Record<Decorator, string>
} {
  return textsFor(DECORATOR_KEYS, (k) => [
    t(`database:decorator.${k}.label`),
    t(`database:decorator.${k}.description`),
  ])
}

export function behavioralTagTexts(): {
  labels: Record<BehavioralTag, string>
  descriptions: Record<BehavioralTag, string>
} {
  return textsFor(BEHAVIORAL_TAG_KEYS, (k) => [
    t(`database:behavioralTag.${k}.label`),
    t(`database:behavioralTag.${k}.description`),
  ])
}

function textsFor<T extends string, K extends string>(
  keys: Record<T, K>,
  read: (k: K) => [string, string],
): { labels: Record<T, string>; descriptions: Record<T, string> } {
  const labels = {} as Record<T, string>
  const descriptions = {} as Record<T, string>
  for (const id of Object.keys(keys) as T[]) {
    const [label, description] = read(keys[id])
    labels[id] = label
    descriptions[id] = description
  }
  return { labels, descriptions }
}

const AGGREGATE_KEYS = {
  count: 'database:aggregate.count',
  count_values: 'database:aggregate.countValues',
  count_empty: 'database:aggregate.countEmpty',
  count_checked: 'database:aggregate.countChecked',
  count_unchecked: 'database:aggregate.countUnchecked',
  sum: 'database:aggregate.sum',
  average: 'database:aggregate.average',
  min: 'database:aggregate.min',
  max: 'database:aggregate.max',
} as const satisfies Record<Aggregate, string>

export function aggregateLabel(a: Aggregate): string {
  const key = AGGREGATE_KEYS[a]
  return key ? t(key) : a
}

const FILTER_OPERATOR_KEYS = {
  equals: 'database:filterOperator.equals',
  not_equals: 'database:filterOperator.notEquals',
  contains: 'database:filterOperator.contains',
  not_contains: 'database:filterOperator.notContains',
  starts_with: 'database:filterOperator.startsWith',
  ends_with: 'database:filterOperator.endsWith',
  gt: 'database:filterOperator.gt',
  gte: 'database:filterOperator.gte',
  lt: 'database:filterOperator.lt',
  lte: 'database:filterOperator.lte',
  before: 'database:filterOperator.before',
  after: 'database:filterOperator.after',
  on_or_before: 'database:filterOperator.onOrBefore',
  on_or_after: 'database:filterOperator.onOrAfter',
  is_empty: 'database:filterOperator.isEmpty',
  is_not_empty: 'database:filterOperator.isNotEmpty',
  contains_any: 'database:filterOperator.containsAny',
  contains_all: 'database:filterOperator.containsAll',
} as const satisfies Record<FilterOperator, string>

export function filterOperatorLabel(op: FilterOperator): string {
  const key = FILTER_OPERATOR_KEYS[op]
  return key ? t(key) : op
}

const VIEW_TYPE_KEYS = {
  table: 'database:viewType.table',
  kanban: 'database:viewType.kanban',
  calendar: 'database:viewType.calendar',
  gallery: 'database:viewType.gallery',
  timeline: 'database:viewType.timeline',
} as const satisfies Record<ViewType, string>

/** Label of a presentation, also the default name of a new view. */
export function viewTypeLabel(viewType: ViewType): string {
  const key = VIEW_TYPE_KEYS[viewType]
  return key ? t(key) : viewType
}

/**
 * The server names a view it creates on its own after its presentation,
 * in English ("Table"). Such a stored default shows in the language on
 * screen; a name the person typed shows as typed.
 */
const SERVER_DEFAULT_NAMES: Record<ViewType, string> = {
  table: 'Table',
  kanban: 'Kanban',
  calendar: 'Calendar',
  gallery: 'Gallery',
  timeline: 'Timeline',
}

/** Display name of a view block, falling back to its presentation's label. */
export function displayViewName(view: Block): string {
  const viewType = parseViewConfig(view.properties).viewType
  const raw = view.properties.name
  if (typeof raw === 'string' && raw.trim() && raw !== SERVER_DEFAULT_NAMES[viewType]) return raw
  return viewTypeLabel(viewType)
}
