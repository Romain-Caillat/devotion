import { useEffect, useState } from 'react'
import { Skeleton } from '@/components/ui/skeleton'

const FLASH_GUARD_MS = 100

/**
 * Story 3.1 (AC6.2) — Suspense fallback for the four lazy-loaded
 * routes. The skeleton is delayed by 100 ms so a fast resolve doesn't
 * produce a perceptible flash; on slower resolves the user sees a
 * centred skeleton placeholder.
 *
 * Implemented with `useState` + `setTimeout` rather than a third-party
 * throttling library — the dependency surface is intentionally tiny.
 */
export function RouteFallback() {
  const [showSkeleton, setShowSkeleton] = useState(false)
  useEffect(() => {
    const handle = setTimeout(() => setShowSkeleton(true), FLASH_GUARD_MS)
    return () => clearTimeout(handle)
  }, [])

  if (!showSkeleton) {
    return <div data-testid="route-fallback-blank" className="flex flex-1" aria-hidden="true" />
  }

  return (
    <div
      data-testid="route-fallback"
      className="flex flex-1 flex-col items-center justify-center gap-4 px-4 py-8"
      aria-busy="true"
      aria-live="polite"
    >
      <Skeleton className="h-8 w-2/3 max-w-[480px]" />
      <Skeleton className="h-4 w-1/2 max-w-[320px]" />
      <Skeleton className="h-4 w-1/3 max-w-[240px]" />
    </div>
  )
}
