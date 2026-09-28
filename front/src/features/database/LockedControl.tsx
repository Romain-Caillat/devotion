import type { ReactNode } from 'react'
import { cn } from '@/lib/utils'

/**
 * platform/work-offline — a structure control that cannot be used now
 * (offline). The reason is the wrapper's tooltip: a disabled button
 * swallows hover in some browsers, its wrapper does not.
 */
export function LockedControl({
  reason,
  children,
  className,
}: {
  reason: string
  children: ReactNode
  className?: string
}) {
  return (
    <span title={reason} data-structure-locked="" className={cn('inline-flex', className)}>
      {children}
    </span>
  )
}
