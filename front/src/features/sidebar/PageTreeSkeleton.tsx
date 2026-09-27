import { useTranslation } from 'react-i18next'
import { Skeleton } from '@/components/ui/skeleton'

export function PageTreeSkeleton() {
  const { t } = useTranslation('sidebar')
  return (
    <div role="status" aria-busy="true" aria-label={t('skeleton.ariaLabel')} className="space-y-1.5 px-2 py-2">
      <div className="flex items-center gap-2 py-1 pl-1">
        <Skeleton className="h-3.5 w-3.5 shrink-0 rounded" />
        <Skeleton className="h-3.5 w-[70%]" />
      </div>
      <div className="flex items-center gap-2 py-1 pl-1">
        <Skeleton className="h-3.5 w-3.5 shrink-0 rounded" />
        <Skeleton className="h-3.5 w-[60%]" />
      </div>
      <div className="flex items-center gap-2 py-1 pl-5">
        <Skeleton className="h-3.5 w-3.5 shrink-0 rounded" />
        <Skeleton className="h-3.5 w-[65%]" />
      </div>
      <div className="flex items-center gap-2 py-1 pl-1">
        <Skeleton className="h-3.5 w-3.5 shrink-0 rounded" />
        <Skeleton className="h-3.5 w-[75%]" />
      </div>
      <div className="flex items-center gap-2 py-1 pl-1">
        <Skeleton className="h-3.5 w-3.5 shrink-0 rounded" />
        <Skeleton className="h-3.5 w-[55%]" />
      </div>
    </div>
  )
}
