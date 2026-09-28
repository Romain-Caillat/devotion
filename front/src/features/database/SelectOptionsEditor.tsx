import { useEffect, useMemo, useRef } from 'react'
import { X } from 'lucide-react'
import { useTranslation } from 'react-i18next'
import type { TFunction } from 'i18next'
import type { OptionColor, SelectOption } from '@/lib/types'
import { OPTION_COLORS } from '@/lib/types'
import { OPTION_COLOR_CLASSES } from './optionColors'

const MAX_OPTION_NAME_LEN = 60
const MAX_OPTIONS = 50

interface SelectOptionsEditorProps {
  value: SelectOption[]
  onChange: (next: SelectOption[]) => void
  /** Propagates validation state to the parent Save button. */
  onValidityChange?: (hasErrors: boolean) => void
  propertyName: string
}

/**
 * Story 2.5 — Select option-list editor embedded inside `PropertyEditor`.
 *
 * - Add, rename, remove, reorder (↑/↓ — keyboard-only, matches the
 *   Story 2.4 SortPopover convention of deferring real DnD).
 * - Client-side validation: empty name, > 60 chars, duplicate case-
 *   insensitive; errors surface inline with red border + below-field
 *   message. Max 50 options.
 * - Colour picker: a horizontal row of 8 swatches + a "None" swatch.
 *   Each swatch is an individually focusable button; the selected one
 *   carries a focus ring. Screen readers hear "{colour}, selected" /
 *   "{colour}".
 * - The PATCH is fired by the parent on its own Save — this component
 *   is a controlled editor, not a network boundary.
 */
export function SelectOptionsEditor({
  value,
  onChange,
  onValidityChange,
  propertyName: _propertyName,
}: SelectOptionsEditorProps) {
  const { t } = useTranslation(['database', 'common'])
  const errors = useMemo(() => validate(value, t), [value, t])
  const inputRefs = useRef<Array<HTMLInputElement | null>>([])
  // Focus the most-recently-added row's name input.
  const pendingFocus = useRef<number | null>(null)

  // Story 2.5 review M7 — emit validity in an effect, never during
  // render. Updating parent state during render warns under React 19
  // strict mode and can cascade into infinite renders.
  useEffect(() => {
    onValidityChange?.(errors.size > 0)
  }, [errors, onValidityChange])

  useEffect(() => {
    if (pendingFocus.current == null) return
    const idx = pendingFocus.current
    pendingFocus.current = null
    inputRefs.current[idx]?.focus()
  }, [value.length])

  const addOption = () => {
    if (value.length >= MAX_OPTIONS) return
    const next: SelectOption = {
      id: crypto.randomUUID(),
      name: '',
      color: undefined,
    }
    pendingFocus.current = value.length
    onChange([...value, next])
  }

  const updateOption = (idx: number, patch: Partial<SelectOption>) => {
    const next = value.map((o, i) => (i === idx ? { ...o, ...patch } : o))
    onChange(next)
  }

  const removeOption = (idx: number) => {
    onChange(value.filter((_, i) => i !== idx))
  }

  const moveOption = (idx: number, delta: -1 | 1) => {
    const target = idx + delta
    if (target < 0 || target >= value.length) return
    const next = [...value]
    ;[next[idx], next[target]] = [next[target], next[idx]]
    onChange(next)
  }

  return (
    <div className="flex flex-col gap-2">
      <fieldset className="flex flex-col gap-2" aria-label={t('selectOptions.groupAriaLabel')}>
        <legend className="text-xs font-medium text-muted-foreground">
          {t('selectOptions.legend')}
        </legend>
        {value.length === 0 && (
          <p className="text-xs text-muted-foreground">
            {t('selectOptions.empty')}
          </p>
        )}
        {value.map((opt, idx) => {
          const err = errors.get(idx)
          return (
            <div key={opt.id} className="flex flex-col gap-1">
              <div className="flex items-center gap-1.5">
                <ColorPicker
                  value={opt.color}
                  onChange={(color) => updateOption(idx, { color })}
                  index={idx + 1}
                />
                <input
                  ref={(el) => {
                    inputRefs.current[idx] = el
                  }}
                  type="text"
                  className={`min-w-0 flex-1 rounded border px-2 py-1 text-sm focus:outline-none focus:ring-2 focus:ring-ring ${
                    err ? 'border-destructive' : 'border-input bg-background'
                  }`}
                  value={opt.name}
                  maxLength={MAX_OPTION_NAME_LEN + 1}
                  aria-label={t('selectOptions.nameAriaLabel', { index: idx + 1 })}
                  aria-invalid={err ? 'true' : undefined}
                  onChange={(e) => updateOption(idx, { name: e.target.value })}
                  onKeyDown={(e) => {
                    if (e.key === 'Enter') {
                      e.preventDefault()
                      // Story 2.5 review M8 — Enter on a non-last row
                      // moves focus to the next row's name input;
                      // Enter on the last row appends a new row and
                      // focuses it.
                      if (idx < value.length - 1) {
                        inputRefs.current[idx + 1]?.focus()
                      } else {
                        addOption()
                      }
                    }
                  }}
                />
                <button
                  type="button"
                  className="rounded p-1 text-muted-foreground hover:bg-muted disabled:opacity-40"
                  aria-label={t('selectOptions.moveUpAriaLabel', { index: idx + 1 })}
                  disabled={idx === 0}
                  onClick={() => moveOption(idx, -1)}
                >
                  ↑
                </button>
                <button
                  type="button"
                  className="rounded p-1 text-muted-foreground hover:bg-muted disabled:opacity-40"
                  aria-label={t('selectOptions.moveDownAriaLabel', { index: idx + 1 })}
                  disabled={idx === value.length - 1}
                  onClick={() => moveOption(idx, 1)}
                >
                  ↓
                </button>
                <button
                  type="button"
                  className="rounded p-1 text-muted-foreground hover:bg-muted"
                  aria-label={t('selectOptions.removeAriaLabel', { index: idx + 1 })}
                  onClick={() => removeOption(idx)}
                >
                  <X size={14} aria-hidden />
                </button>
              </div>
              {err && (
                <p className="pl-8 text-xs text-destructive" role="alert">
                  {err}
                </p>
              )}
            </div>
          )
        })}
        <button
          type="button"
          className="self-start rounded px-2 py-1 text-xs text-muted-foreground hover:bg-muted disabled:opacity-40"
          onClick={addOption}
          disabled={value.length >= MAX_OPTIONS}
        >
          {t('selectOptions.add')}
        </button>
      </fieldset>
    </div>
  )
}

interface ColorPickerProps {
  value: OptionColor | undefined
  onChange: (next: OptionColor | undefined) => void
  /** 1-based position of the option, for the accessible name. */
  index: number
}

/**
 * Story 2.5 review M6 — swatch row instead of a single cycling button.
 *
 * - 8 colour swatches + a "None" swatch for neutral / clear.
 * - Each swatch is an individually focusable `<button role="radio">`
 *   inside a `<div role="radiogroup">` so screen readers can announce
 *   the full choice set instead of cycling through opaque states.
 * - The selected swatch carries an inset focus ring; arrow keys are
 *   handled natively by the radiogroup pattern via Tab ordering.
 */
function ColorPicker({ value, onChange, index }: ColorPickerProps) {
  const { t } = useTranslation(['database', 'common'])
  return (
    <div
      role="radiogroup"
      aria-label={t('selectOptions.colorAriaLabel', { index })}
      className="flex items-center gap-0.5"
    >
      <button
        type="button"
        role="radio"
        aria-checked={value === undefined}
        aria-label={t('common:colors.none')}
        title={t('common:colors.none')}
        className={`h-5 w-5 rounded-full border border-border bg-background focus:outline-none focus:ring-2 focus:ring-ring ${
          value === undefined ? 'ring-2 ring-ring' : ''
        }`}
        onClick={() => onChange(undefined)}
      />
      {OPTION_COLORS.map((colour) => (
        <button
          key={colour}
          type="button"
          role="radio"
          aria-checked={value === colour}
          aria-label={t(`common:colors.${colour}`)}
          title={t(`common:colors.${colour}`)}
          className={`h-5 w-5 rounded-full border border-border focus:outline-none focus:ring-2 focus:ring-ring ${
            OPTION_COLOR_CLASSES[colour]
          } ${value === colour ? 'ring-2 ring-ring' : ''}`}
          onClick={() => onChange(colour)}
        />
      ))}
    </div>
  )
}

function validate(options: SelectOption[], t: TFunction<'database'>): Map<number, string> {
  const errors = new Map<number, string>()
  const seen = new Map<string, number>()
  options.forEach((opt, idx) => {
    const trimmed = opt.name.trim()
    if (trimmed.length === 0) {
      errors.set(idx, t('selectOptions.errors.empty'))
      return
    }
    if (trimmed.length > MAX_OPTION_NAME_LEN) {
      errors.set(idx, t('selectOptions.errors.tooLong', { max: MAX_OPTION_NAME_LEN }))
      return
    }
    const lower = trimmed.toLowerCase()
    if (seen.has(lower)) {
      errors.set(idx, t('selectOptions.errors.duplicate'))
      return
    }
    seen.set(lower, idx)
  })
  return errors
}
