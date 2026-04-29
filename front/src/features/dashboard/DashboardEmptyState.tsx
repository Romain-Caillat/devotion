import { LayoutDashboard } from 'lucide-react'
import { type Block } from '@/lib/types'
import { WidgetPicker } from './WidgetPicker'

interface DashboardEmptyStateProps {
  /** Identifier of the parent dashboard. The CTA's WidgetPicker
   * targets this id. */
  dashboardId: string
  /** Forwarded to the picker — called after the first widget lands so
   * the parent (`DashboardView`) replaces its in-memory block. */
  onWidgetAdded?: (updated: Block) => void
  /** Story 3.6 — read-only variant for the wall route. The
   * `<WidgetPicker>` CTA is suppressed; the empty state shows
   * informational copy only ("Add some from the editing dashboard"). */
  wallMode?: boolean
}

/**
 * Story 3.2 — empty-state panel rendered inside the dashboard grid
 * when `properties.layout` is empty. The "Add your first widget" CTA
 * is now functional: clicking it opens a `<WidgetPicker>` (Step 1
 * type → Step 2 data source). Story 3.1's disabled / `aria-disabled`
 * affordance is replaced.
 *
 * Accessibility:
 *   - `<section role="region" aria-label="Empty dashboard">` keeps
 *     the landmark navigation that Story 3.1 introduced.
 *   - The CTA is a real `<button>` — the `<WidgetPicker>` wraps it
 *     in a `<PopoverTrigger asChild>`. Tab traversal still reaches
 *     the helper text via `aria-describedby`.
 */
export function DashboardEmptyState({
  dashboardId,
  onWidgetAdded,
  wallMode = false,
}: DashboardEmptyStateProps) {
  return (
    <section
      role="region"
      aria-label="Empty dashboard"
      className="col-span-full flex min-h-[60vh] items-center justify-center"
    >
      <div className="flex flex-col items-center gap-4 text-center">
        <LayoutDashboard size={48} className="text-muted-foreground" />
        <div>
          <h2 className="text-xl font-semibold text-foreground">
            This dashboard is empty
          </h2>
          <p className="mt-1 text-sm text-muted-foreground">
            {wallMode
              ? 'No widgets yet. Add some from the editing dashboard.'
              : 'Widgets show data from your databases at a glance.'}
          </p>
        </div>
        {!wallMode && (
          <>
            <WidgetPicker
              dashboardId={dashboardId}
              onWidgetAdded={onWidgetAdded}
              triggerLabel="Add your first widget"
              triggerAriaLabel="Add your first widget"
              triggerAriaDescribedBy="add-widget-hint"
              triggerClassName="inline-flex items-center gap-2 rounded-md border border-border bg-background px-4 py-2 text-sm font-medium hover:bg-muted focus:outline-none focus:ring-1 focus:ring-ring"
            />
            <p id="add-widget-hint" className="sr-only">
              Pick a widget type, then a database to display.
            </p>
          </>
        )}
      </div>
    </section>
  )
}
