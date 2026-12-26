import { Eye } from 'lucide-react'
import { useTranslation } from 'react-i18next'

/** Said on a page, database or dashboard this person may read but not change. */
export function ReadOnlyBadge() {
  const { t } = useTranslation('common')
  return (
    <span
      className="inline-flex shrink-0 items-center gap-1 rounded-md bg-muted px-2 py-1 text-xs text-muted-foreground"
      title={t('readOnly.hint')}
    >
      <Eye size={12} aria-hidden="true" />
      {t('readOnly.label')}
    </span>
  )
}
