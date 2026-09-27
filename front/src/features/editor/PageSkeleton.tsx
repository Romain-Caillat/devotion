import { useTranslation } from 'react-i18next'
import { Skeleton } from '@/components/ui/skeleton'

export function PageSkeleton() {
  const { t } = useTranslation('editor')
  return (
    <div role="status" aria-busy="true" aria-label={t('pageView.loading')} className="flex-1 px-4 py-8 md:px-24 md:py-12">
      <div className="w-full">
        <Skeleton className="h-10 w-1/2 mb-6" />
        <div className="space-y-3">
          <Skeleton className="h-4 w-full" />
          <Skeleton className="h-4 w-[90%]" />
          <Skeleton className="h-4 w-[75%]" />
          <Skeleton className="h-4 w-[85%]" />
        </div>
      </div>
    </div>
  )
}
