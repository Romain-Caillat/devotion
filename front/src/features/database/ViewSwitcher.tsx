import { ALL_VIEW_TYPES, type Property, type ViewType } from '@/lib/types'
import { Tabs, TabsList, TabsTrigger } from '@/components/ui/tabs'

interface ViewSwitcherProps {
  schema: Property[]
  activeViewType: ViewType
  onChange: (next: ViewType) => void
  /**
   * When true, the tablist renders inert (no clicks fire onChange) but
   * keeps the same `role="tablist"` semantics so a screen-reader user
   * hears the same structure under both states. Mirrors the disabled-
   * fallback behaviour of `DatabaseToolbar` for views whose backing
   * `collection-view` block failed to load (Story 2.4).
   */
  disabled?: boolean
}

interface TabSpec {
  value: ViewType
  label: string
  /** Set to a non-empty string when the schema lacks the precondition
   *  property for this viewType — surfaced via the trigger's `title`
   *  attribute exactly like Stories 2.5 / 2.6 / 2.8. */
  hint?: string
}

/**
 * Story 2.9 — `<ViewSwitcher>` replaces the toolbar's view-type
 * radiogroup with a true `role="tablist"` (shadcn `Tabs` primitive,
 * built on `@base-ui/react`). Each tab maps to one viewType — `value`
 * is the canonical snake_case wire string (`'table'` / `'kanban'` /
 * `'calendar'` / `'gallery'` / `'timeline'`).
 *
 * Keyboard interactions are inherited from the Tabs primitive:
 * - ArrowLeft / ArrowRight cycle through tabs (wrap-around)
 * - Home / End jump to first / last
 * - Tab moves out of the tablist into the tabpanel
 *
 * Precondition hints (`title` attribute) carry over verbatim from
 * Stories 2.5 / 2.6 / 2.8: Kanban requires a Select property, Calendar
 * + Timeline require a Date property. The tab stays clickable so the
 * empty-state CTA inside each view can guide the user to add the
 * column inline (consistent precedent across all 5 views).
 */
export function ViewSwitcher({
  schema,
  activeViewType,
  onChange,
  disabled,
}: ViewSwitcherProps) {
  const hasSelect = schema.some((p) => p.type === 'select')
  const hasDate = schema.some((p) => p.type === 'date')

  const tabs: TabSpec[] = [
    { value: 'table', label: 'Table' },
    {
      value: 'kanban',
      label: 'Kanban',
      hint: hasSelect ? undefined : 'Add a Select column to enable Kanban.',
    },
    {
      value: 'calendar',
      label: 'Calendar',
      hint: hasDate ? undefined : 'Add a Date column to enable Calendar.',
    },
    { value: 'gallery', label: 'Gallery' },
    {
      value: 'timeline',
      label: 'Timeline',
      hint: hasDate ? undefined : 'Add a Date column to enable Timeline.',
    },
  ]

  // Defensive — the precondition list above is keyed by viewType. If
  // ALL_VIEW_TYPES grows ahead of this component, the build catches
  // the mismatch via the `Property[]` schema type, but assert here too
  // so a regression is loud.
  if (tabs.length !== ALL_VIEW_TYPES.length) {
    throw new Error(
      `ViewSwitcher tab count (${tabs.length}) drifted from ALL_VIEW_TYPES (${ALL_VIEW_TYPES.length}); update the tabs array.`,
    )
  }

  return (
    <Tabs
      value={activeViewType}
      onValueChange={(v) => {
        if (disabled) return
        onChange(v as ViewType)
      }}
      aria-disabled={disabled || undefined}
    >
      <TabsList variant="line" className="h-8 max-w-full overflow-x-auto pointer-coarse:h-11" aria-label="Database views">
        {tabs.map((tab) => (
          <TabsTrigger
            key={tab.value}
            value={tab.value}
            title={tab.hint}
            disabled={disabled}
            className="px-3 text-xs"
          >
            {tab.label}
          </TabsTrigger>
        ))}
      </TabsList>
    </Tabs>
  )
}
