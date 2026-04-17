import { useId } from 'react'

interface TagChipFieldProps<T extends string> {
  legend: string
  options: readonly T[]
  labels: Record<T, string>
  descriptions: Record<T, string>
  selected: T[]
  onChange: (next: T[]) => void
}

/**
 * Accessible multi-select chip grid built on native checkboxes.
 *
 * Renders as `<fieldset>` with a `<legend>`; each option is a `<label>`
 * wrapping an `<input type="checkbox">`. Native checkboxes give us
 * keyboard operation (Space toggles), screen reader support, and clean
 * `axe-core` passes without custom ARIA gymnastics. The description of
 * each option is exposed via `aria-describedby` on the input.
 *
 * Used by `PropertyEditor` for the three Advanced sections (Semantic
 * Tags, Decorators, Behavioral Tags).
 */
export function TagChipField<T extends string>({
  legend,
  options,
  labels,
  descriptions,
  selected,
  onChange,
}: TagChipFieldProps<T>) {
  const groupId = useId()
  const selectedSet = new Set(selected)

  const toggle = (option: T) => {
    if (selectedSet.has(option)) {
      onChange(selected.filter((s) => s !== option))
    } else {
      onChange([...selected, option])
    }
  }

  return (
    <fieldset className="flex flex-col gap-1.5 border-0 p-0">
      <legend className="text-xs font-medium text-foreground">{legend}</legend>
      <div className="flex flex-wrap gap-1.5">
        {options.map((option) => {
          const checked = selectedSet.has(option)
          const labelId = `${groupId}-${option}-label`
          const descId = `${groupId}-${option}-desc`
          return (
            <label
              key={option}
              className="group inline-flex cursor-pointer items-center gap-1 rounded-full border border-input bg-background px-2 py-0.5 text-[11px] text-muted-foreground hover:border-ring has-[:checked]:border-primary has-[:checked]:bg-primary/10 has-[:checked]:text-foreground"
            >
              <input
                type="checkbox"
                className="sr-only"
                checked={checked}
                onChange={() => toggle(option)}
                // Explicit aria-labelledby so the accessible name comes
                // ONLY from the label span — not from the sr-only
                // description span or the ✓/+ decoration. This keeps
                // Testing Library's `getByRole('checkbox', { name })`
                // queries unambiguous even when descriptions happen to
                // contain the same keywords as other chips' labels.
                aria-labelledby={labelId}
                aria-describedby={descId}
              />
              <span aria-hidden="true" className="text-sm leading-none">
                {checked ? '✓' : '+'}
              </span>
              <span id={labelId}>{labels[option]}</span>
              <span id={descId} className="sr-only">
                {descriptions[option]}
              </span>
            </label>
          )
        })}
      </div>
    </fieldset>
  )
}
