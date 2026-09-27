import { Filter as FilterIcon, X } from 'lucide-react'
import { useTranslation } from 'react-i18next'
import { Popover, PopoverContent, PopoverTrigger } from '@/components/ui/popover'
import {
  OPERATORS_BY_TYPE,
  isComputedType,
  isFilterableType,
  operatorTakesValue,
  type Filter,
  type FilterOperator,
  type Property,
  type PropertyType,
} from '@/lib/types'
import { CellRenderer } from './cells'
import { filterOperatorLabel } from './labels'

interface FilterPopoverProps {
  schema: Property[]
  filters: Filter[]
  onChange: (filters: Filter[]) => void
  open: boolean
  onOpenChange: (open: boolean) => void
}

/**
 * Filter popover — list of (property, operator, value) rows combined
 * with AND. Operators adapt to the selected property's type; value
 * editor reuses Story 2.3 `CellRenderer` in edit mode (no new cell
 * component).
 *
 * Disabled property types (ApiEmbed) are hidden from
 * the property picker; Select/MultiSelect/Relation/File fall back to
 * a plain `<input>` for the value (full pickers arrive in later
 * stories — see Story 2.3 placeholder-cell deferral note).
 */
export function FilterPopover({
  schema,
  filters,
  onChange,
  open,
  onOpenChange,
}: FilterPopoverProps) {
  const { t } = useTranslation('database')
  const filterable = schema.filter((p) => isFilterableType(p.type))
  const count = filters.length

  const addFilter = () => {
    // Fall back to nothing when the schema has no filterable
    // properties — pushing a filter keyed on a disallowed type makes
    // the backend reject on the very next PATCH with "operator not
    // compatible". The "+ Add filter" button is also disabled below.
    const defaultProp = filterable[0]
    if (!defaultProp) return
    const ops = OPERATORS_BY_TYPE[defaultProp.type]
    const defaultOp: FilterOperator = ops[0] ?? 'equals'
    onChange([
      ...filters,
      { property: defaultProp.name, operator: defaultOp, value: undefined },
    ])
  }

  const removeFilter = (idx: number) => {
    onChange(filters.filter((_, i) => i !== idx))
  }

  const updateFilter = (idx: number, patch: Partial<Filter>) => {
    onChange(
      filters.map((f, i) =>
        i === idx
          ? (() => {
              const next = { ...f, ...patch }
              // If the property changed, reset the operator + value
              // (operators of the new type may not accept the old
              // value's shape — document in §Frontend UX Notes).
              if (patch.property && patch.property !== f.property) {
                const newProp = schema.find((p) => p.name === patch.property)
                if (newProp) {
                  const ops = OPERATORS_BY_TYPE[newProp.type]
                  next.operator = ops[0] ?? 'equals'
                  next.value = undefined
                }
              }
              return next
            })()
          : f,
      ),
    )
  }

  return (
    <Popover open={open} onOpenChange={onOpenChange}>
      <PopoverTrigger
        className="inline-flex items-center gap-1.5 rounded-md px-2 py-1 text-xs text-muted-foreground pointer-coarse:min-h-11 hover:bg-muted hover:text-foreground focus:outline-none focus:ring-2 focus:ring-ring"
        aria-label={t('filter.trigger')}
      >
        <FilterIcon size={14} aria-hidden />
        <span>{count > 0 ? t('filter.triggerCount', { count }) : t('filter.trigger')}</span>
      </PopoverTrigger>
      <PopoverContent
        sheet
        align="start"
        className="w-[min(28rem,calc(100vw-2rem))] p-3"
        aria-label={t('filter.popoverAriaLabel')}
      >
        <div className="flex flex-col gap-2">
          {filters.length === 0 && (
            <p className="text-xs text-muted-foreground">{t('filter.empty')}</p>
          )}
          {filters.map((filter, idx) => {
            const prop = schema.find(
              (p) => p.name.toLowerCase() === filter.property.toLowerCase(),
            )
            const propType: PropertyType = prop?.type ?? 'text'
            const allowedOps = OPERATORS_BY_TYPE[propType]
            const operator = filterOperatorLabel(filter.operator)
            return (
              <fieldset
                key={idx}
                className="flex items-center gap-1.5 border-b border-border pb-2"
              >
                <legend className="sr-only">
                  {t('filter.rowLegend', { index: idx + 1, property: filter.property, operator })}
                </legend>
                <select
                  aria-label={t('filter.propertyAriaLabel')}
                  className="rounded border border-border bg-background px-1.5 py-1 text-xs pointer-coarse:min-h-11"
                  value={filter.property}
                  onChange={(e) => updateFilter(idx, { property: e.target.value })}
                >
                  {filterable.map((p) => (
                    <option key={p.name} value={p.name}>
                      {p.name}
                    </option>
                  ))}
                </select>
                <select
                  aria-label={t('filter.operatorAriaLabel')}
                  className="rounded border border-border bg-background px-1.5 py-1 text-xs pointer-coarse:min-h-11"
                  value={filter.operator}
                  onChange={(e) => {
                    const newOp = e.target.value as FilterOperator
                    const takes = operatorTakesValue(newOp)
                    // When cycling from a no-value operator (is_empty)
                    // back to a value-taking one, `filter.value` is
                    // still `undefined` from the prior clear — the
                    // next PATCH would reject "Operator … requires a
                    // value". Seed a type-sensible default so the UI
                    // round-trips cleanly.
                    const nextValue =
                      takes && filter.value === undefined
                        ? defaultFilterValue(propType)
                        : takes
                        ? filter.value
                        : undefined
                    updateFilter(idx, { operator: newOp, value: nextValue })
                  }}
                >
                  {allowedOps.map((op) => (
                    <option key={op} value={op}>
                      {filterOperatorLabel(op)}
                    </option>
                  ))}
                </select>
                {operatorTakesValue(filter.operator) && prop && (
                  <div className="flex-1">
                    <FilterValueInput
                      property={prop}
                      value={filter.value}
                      onChange={(v) => updateFilter(idx, { value: v })}
                    />
                  </div>
                )}
                <button
                  type="button"
                  className="ml-auto inline-flex h-6 w-6 items-center justify-center rounded pointer-coarse:h-11 pointer-coarse:w-11 text-muted-foreground hover:bg-muted hover:text-foreground focus:outline-none focus:ring-2 focus:ring-ring"
                  aria-label={t('filter.removeAriaLabel', { property: filter.property, operator })}
                  onClick={() => removeFilter(idx)}
                >
                  <X size={14} aria-hidden />
                </button>
              </fieldset>
            )
          })}
          <button
            type="button"
            className="self-start rounded px-2 py-1 text-xs pointer-coarse:min-h-11 text-muted-foreground hover:bg-muted hover:text-foreground focus:outline-none focus:ring-2 focus:ring-ring"
            onClick={addFilter}
            disabled={filterable.length === 0}
          >
            {t('filter.add')}
          </button>
        </div>
      </PopoverContent>
    </Popover>
  )
}

function defaultFilterValue(type: PropertyType): unknown {
  switch (type) {
    case 'number':
      return 0
    case 'boolean':
      return false
    case 'date': {
      // Commit UTC-midnight ISO (matches DateCell canonical form). A
      // locale-`YYYY-MM-DD` would flip to "tomorrow" on a user at UTC+13
      // at 23:00 local and diverge from how an edit from DateCell is
      // shaped on the wire.
      const now = new Date()
      const utc = new Date(
        Date.UTC(now.getUTCFullYear(), now.getUTCMonth(), now.getUTCDate()),
      )
      return utc.toISOString().replace(/\.\d{3}Z$/, 'Z')
    }
    case 'multi-select':
      return []
    default:
      return ''
  }
}

interface FilterValueInputProps {
  property: Property
  value: unknown
  onChange: (value: unknown) => void
}

/**
 * Type-aware value input for a filter row. Always dispatches through
 * `CellRenderer` in `alwaysEditing` mode — for text/number/date/
 * boolean this produces the Story 2.3 inline editor; for the deferred
 * types (select / multi-select / relation / file) `CellRenderer` falls
 * through to `PlaceholderCell`, which renders a non-editable placeholder
 * with a tooltip pointing at the future picker story.
 *
 * Users wanting to filter on a deferred-type column today should use
 * `is_empty` / `is_not_empty` operators, which hide the value input
 * entirely via `operatorTakesValue()`.
 */
function FilterValueInput({ property, value, onChange }: FilterValueInputProps) {
  const { t } = useTranslation('database')
  // A computed column has no editor of its own; its operand is typed as
  // text and compared by the server (numbers numerically).
  const editable: Property = isComputedType(property.type)
    ? { name: property.name, type: 'text' }
    : property
  return (
    <CellRenderer
      property={editable}
      value={value}
      onCommit={onChange}
      ariaLabel={t('filter.valueAriaLabel', { name: property.name })}
      alwaysEditing
    />
  )
}

