import { Database, FileText, LayoutDashboard, Plus } from 'lucide-react'
import { useTranslation } from 'react-i18next'

interface EmptyStateProps {
  onCreatePage: () => void
  onCreateDatabase: () => void
  /** Story 3.1: third CTA — present once dashboards are a navigable kind. */
  onCreateDashboard?: () => void
}

/**
 * The "nothing here yet" placeholder shown when the user lands on the
 * app root with no active page/database selected. Extracted from
 * `App.tsx` so the same shell can be reused (e.g. trash view, search
 * view, filtered lists) without carrying App's state/handlers along.
 *
 * Presentation-only — all behavior is wired through props. No feature
 * flags, no side effects, no routing.
 */
export function EmptyState({
  onCreatePage,
  onCreateDatabase,
  onCreateDashboard,
}: EmptyStateProps) {
  const { t } = useTranslation('editor')
  return (
    <div className="flex flex-1 items-center justify-center">
      <div className="flex flex-col items-center gap-4 text-center">
        <FileText size={48} className="text-muted-foreground" />
        <div>
          <h2 className="text-xl font-semibold text-foreground">{t('emptyState.title')}</h2>
          <p className="mt-1 text-sm text-muted-foreground">
            {t('emptyState.intro')}
          </p>
        </div>
        <div className="flex flex-wrap items-center justify-center gap-2">
          <button
            onClick={onCreatePage}
            className="inline-flex items-center gap-2 rounded-md bg-primary px-4 py-2 text-sm font-medium text-primary-foreground hover:bg-primary/90"
          >
            <Plus size={16} />
            {t('emptyState.createPage')}
          </button>
          <button
            onClick={onCreateDatabase}
            className="inline-flex items-center gap-2 rounded-md border border-border bg-background px-4 py-2 text-sm font-medium text-foreground hover:bg-muted"
          >
            <Database size={16} />
            {t('emptyState.createDatabase')}
          </button>
          {onCreateDashboard && (
            <button
              onClick={onCreateDashboard}
              className="inline-flex items-center gap-2 rounded-md border border-border bg-background px-4 py-2 text-sm font-medium text-foreground hover:bg-muted"
            >
              <LayoutDashboard size={16} />
              {t('emptyState.createDashboard')}
            </button>
          )}
        </div>
      </div>
    </div>
  )
}
