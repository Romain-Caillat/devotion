import type { Block, Property } from '@/lib/types'

/**
 * Story 2.7 — extracted from `KanbanCard::pickPreviews` so both Kanban
 * and Gallery cards share one tested preview-selection rule. The
 * selection contract is unchanged from Story 2.5: skip the title
 * pseudo-property, skip disabled types (formula/rollup/api-embed),
 * skip null / empty-string values, take in `schema` order until cap.
 *
 * Callers may pass `excludeProperty` to additionally drop a specific
 * column (Kanban excludes its `groupProperty`; Gallery has no axis
 * property to skip).
 */
export interface CardPreview {
  property: Property
  value: unknown
}

interface PickPreviewsOptions {
  /** Drop this property from the preview list (Kanban: the group axis). */
  excludeProperty?: Property
  /** Maximum number of previews to return. Defaults to 3. */
  cap?: number
}

export function pickPreviews(
  entry: Block,
  schema: Property[],
  options: PickPreviewsOptions = {},
): CardPreview[] {
  const { excludeProperty, cap = 3 } = options
  const values = entry.properties.values
  const valuesMap =
    typeof values === 'object' && values !== null
      ? (values as Record<string, unknown>)
      : {}
  const out: CardPreview[] = []
  for (const property of schema) {
    if (out.length >= cap) break
    if (property.name.toLowerCase() === 'title') continue
    if (excludeProperty && property.name === excludeProperty.name) continue
    if (
      property.type === 'formula' ||
      property.type === 'rollup' ||
      property.type === 'api-embed'
    )
      continue
    const value = valuesMap[property.name]
    if (value == null || value === '') continue
    out.push({ property, value })
  }
  return out
}
