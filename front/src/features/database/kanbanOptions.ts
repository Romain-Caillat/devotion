import type { SelectOption } from '@/lib/types'

/** `platform/unify-item-menus` — the option list after a Kanban column
 *  header edit: `next` replaces the option `id`, or `null` removes it.
 *  Order is kept, so the columns do not move. */
export function editedOptions(
  options: SelectOption[],
  id: string,
  next: SelectOption | null,
): SelectOption[] {
  if (next === null) return options.filter((o) => o.id !== id)
  return options.map((o) => (o.id === id ? next : o))
}
