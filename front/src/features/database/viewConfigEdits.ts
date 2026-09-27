import type { Property, ViewConfig } from '@/lib/types'

/**
 * polish-columns — a view's settings once `property` was deleted: the
 * same cleanup the server applied to the stored views (filters and
 * sorts on it dropped, grouping cleared, no longer hidden, its options
 * no longer hidden Kanban columns). Applied to the settings on screen
 * so the next entry fetch does not send a column that is gone.
 */
export function forgetProperty(config: ViewConfig, property: Property): ViewConfig {
  const name = property.name.toLowerCase()
  const options = new Set((property.options ?? []).map((o) => o.id))
  return {
    ...config,
    filters: config.filters.filter((f) => f.property.toLowerCase() !== name),
    sorts: config.sorts.filter((s) => s.property.toLowerCase() !== name),
    groupBy: config.groupBy?.toLowerCase() === name ? null : config.groupBy,
    hiddenProperties: config.hiddenProperties.filter((h) => h.toLowerCase() !== name),
    hiddenOptions: config.hiddenOptions.filter((id) => !options.has(id)),
  }
}
