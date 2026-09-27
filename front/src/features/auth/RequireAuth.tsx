import type { ReactNode } from 'react'
import { Navigate, useLocation } from 'react-router'
import { useTranslation } from 'react-i18next'
import { useAuth } from '@/lib/auth'

interface RequireAuthProps {
  children: ReactNode
}

/**
 * Story 4.1 — route-level auth guard. Wrap any element that requires
 * an authenticated user. While the silent-refresh-on-mount is in
 * flight, render a transparent skeleton instead of redirecting (to
 * avoid a `/page/:id` → `/login` → `/page/:id` flicker on every
 * cold load).
 */
export function RequireAuth({ children }: RequireAuthProps) {
  const { t } = useTranslation('common')
  const { user, isAuthenticating } = useAuth()
  const location = useLocation()

  if (isAuthenticating) {
    return (
      <div
        data-testid="auth-loading"
        className="flex flex-1 items-center justify-center text-muted-foreground"
        aria-busy="true"
        aria-live="polite"
      >
        {t('status.loading')}
      </div>
    )
  }

  if (!user) {
    return (
      <Navigate
        to="/login"
        replace
        state={{ from: location.pathname + location.search }}
      />
    )
  }

  return <>{children}</>
}
