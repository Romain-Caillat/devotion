import { useEffect, useRef, useState } from 'react'
import { Popover, PopoverContent, PopoverTrigger } from '@/components/ui/popover'
import { addProperty } from '@/lib/api'
import { errorMessage } from '@/lib/utils'
import {
  ALL_PROPERTY_TYPES,
  DISABLED_PROPERTY_TYPES,
  PROPERTY_TYPE_LABELS,
  type Block,
  type Property,
  type PropertyType,
} from '@/lib/types'
import { Plus } from 'lucide-react'

interface PropertyEditorProps {
  collectionId: string
  existingSchema: Property[]
  onPropertyAdded: (updated: Block) => void
}

/**
 * Popover for adding a new property to a collection's schema.
 *
 * Inline validation (non-empty name + case-insensitive duplicate check) is
 * for UX snappiness; the backend remains the authority for both rules.
 * Disabled property types (Formula, Rollup, ApiEmbed) are visible in the
 * picker but cannot be selected — the option carries an explanatory tooltip.
 */
export function PropertyEditor({
  collectionId,
  existingSchema,
  onPropertyAdded,
}: PropertyEditorProps) {
  const [open, setOpen] = useState(false)
  const [name, setName] = useState('')
  const [type, setType] = useState<PropertyType>('text')
  const [error, setError] = useState<string | null>(null)
  const [submitting, setSubmitting] = useState(false)
  const nameInputRef = useRef<HTMLInputElement>(null)

  // Reset form whenever the popover opens.
  useEffect(() => {
    if (open) {
      setName('')
      setType('text')
      setError(null)
      // The popover is portaled — focus the input on the next tick so the
      // popup is mounted before we try to focus.
      requestAnimationFrame(() => nameInputRef.current?.focus())
    }
  }, [open])

  const validateLocal = (value: string): string | null => {
    const trimmed = value.trim()
    if (!trimmed) return 'Name is required'
    const duplicate = existingSchema.some(
      (p) => p.name.toLowerCase() === trimmed.toLowerCase(),
    )
    if (duplicate) return 'A property with this name already exists'
    if (DISABLED_PROPERTY_TYPES.has(type)) return 'This type is not yet supported'
    return null
  }

  const handleSubmit = async (event: React.FormEvent) => {
    event.preventDefault()
    const validationError = validateLocal(name)
    if (validationError) {
      setError(validationError)
      return
    }
    setSubmitting(true)
    setError(null)
    try {
      const updated = await addProperty(collectionId, name.trim(), type)
      onPropertyAdded(updated)
      setOpen(false)
    } catch (e) {
      const message = errorMessage(e, 'Failed to add property')
      setError(message)
    } finally {
      setSubmitting(false)
    }
  }

  return (
    <Popover open={open} onOpenChange={setOpen}>
      <PopoverTrigger
        type="button"
        className="inline-flex items-center gap-1 rounded px-2 py-1 text-xs font-medium text-muted-foreground hover:bg-muted hover:text-foreground"
        aria-label="Add property"
      >
        <Plus size={12} aria-hidden="true" />
        Add property
      </PopoverTrigger>
      <PopoverContent className="w-72" align="start" aria-label="Add property">
        <form onSubmit={handleSubmit} className="flex flex-col gap-2.5">
          <label className="flex flex-col gap-1 text-xs">
            <span className="font-medium text-foreground">Name</span>
            <input
              ref={nameInputRef}
              type="text"
              value={name}
              onChange={(e) => {
                setName(e.target.value)
                if (error) setError(null)
              }}
              placeholder="Property name"
              maxLength={128}
              className="rounded border border-input bg-background px-2 py-1 text-sm focus:outline-none focus:ring-1 focus:ring-ring"
              aria-invalid={error != null}
              aria-describedby={error ? 'property-editor-error' : undefined}
            />
          </label>
          <label className="flex flex-col gap-1 text-xs">
            <span className="font-medium text-foreground">Type</span>
            <select
              value={type}
              onChange={(e) => setType(e.target.value as PropertyType)}
              className="rounded border border-input bg-background px-2 py-1 text-sm focus:outline-none focus:ring-1 focus:ring-ring"
              aria-label="Property type"
            >
              {ALL_PROPERTY_TYPES.map((t) => {
                const disabled = DISABLED_PROPERTY_TYPES.has(t)
                return (
                  // `title` on <option> is honored in the accessibility
                  // tree (screen readers read it) but is NOT rendered as
                  // a tooltip by Chrome/Safari — so we append the notice
                  // inline to the label and surface a persistent note
                  // below the picker. Do not remove the title attribute
                  // (assistive tech depends on it).
                  <option
                    key={t}
                    value={t}
                    disabled={disabled}
                    title={disabled ? 'Coming in a later story' : undefined}
                  >
                    {PROPERTY_TYPE_LABELS[t]}
                    {disabled ? ' — Coming in a later story' : ''}
                  </option>
                )
              })}
            </select>
          </label>
          {/*
            Persistent note — tells sighted users that certain types are
            disabled and why, since browsers do not render <option title>
            tooltips. Visible at all times (not gated on type selection),
            so the constraint is discoverable before someone tries to
            pick a disabled type.
          */}
          <p className="text-[11px] text-muted-foreground">
            Formula, Rollup, and API/Embed types are coming in a later story.
          </p>
          {error && (
            <p
              id="property-editor-error"
              role="alert"
              className="text-[11px] text-destructive"
            >
              {error}
            </p>
          )}
          <div className="flex justify-end gap-2 pt-1">
            <button
              type="button"
              onClick={() => setOpen(false)}
              className="rounded px-2 py-1 text-xs text-muted-foreground hover:bg-muted hover:text-foreground"
            >
              Cancel
            </button>
            <button
              type="submit"
              disabled={submitting}
              className="rounded bg-primary px-2 py-1 text-xs font-medium text-primary-foreground hover:bg-primary/90 disabled:opacity-50"
            >
              {submitting ? 'Adding...' : 'Add'}
            </button>
          </div>
        </form>
      </PopoverContent>
    </Popover>
  )
}
