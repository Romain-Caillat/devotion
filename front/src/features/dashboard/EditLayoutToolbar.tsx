import { useTranslation } from 'react-i18next'
interface EditLayoutToolbarProps {
  /** Disables the Done button + sets `aria-busy` while the bulk PATCH
   * round-trip is in flight. */
  saving: boolean
  /** Commits the current draft (caller fires `patchLayout` and either
   * applies the response or surfaces an error toast). */
  onSave: () => void
  /** Reverts the draft to the snapshot taken at edit-mode start. */
  onCancel: () => void
}

/**
 * Story 3.4 — header-aligned toolbar shown while the dashboard is in
 * edit-mode. Pure presentational shell: visibility + state are owned by
 * `<DashboardView>` (AC4 / AC10).
 *
 * Mobile gating happens at the parent (the "Edit layout" trigger is
 * hidden below `md:`); this toolbar inherits that gate transitively.
 */
export function EditLayoutToolbar({ saving, onSave, onCancel }: EditLayoutToolbarProps) {
  const { t } = useTranslation(['dashboard', 'common'])
  return (
    <div
      role="toolbar"
      aria-label={t('editToolbar.ariaLabel')}
      className="flex shrink-0 items-center gap-2"
    >
      <span className="hidden text-xs text-muted-foreground md:inline">
        {t('editToolbar.hint')}
      </span>
      <button
        type="button"
        onClick={onCancel}
        className="inline-flex items-center rounded-md border border-border bg-background px-3 py-1.5 text-sm font-medium hover:bg-muted focus:outline-none focus:ring-1 focus:ring-ring"
      >
        {t('common:actions.cancel')}
      </button>
      <button
        type="button"
        onClick={onSave}
        disabled={saving}
        aria-busy={saving}
        className="inline-flex items-center rounded-md bg-primary px-3 py-1.5 text-sm font-medium text-primary-foreground hover:bg-primary/90 focus:outline-none focus:ring-1 focus:ring-ring disabled:opacity-60"
      >
        {t('common:actions.done')}
      </button>
    </div>
  )
}
