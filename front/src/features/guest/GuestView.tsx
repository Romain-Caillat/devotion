import { useCallback, useEffect, useState } from 'react'
import { useTranslation } from 'react-i18next'
import { useNavigate, useParams } from 'react-router'
import { ApiError, getBlockGql, getShareTokenContext, registerGuestToken } from '@/lib/api'
import { GuestBaseContext } from '@/lib/entryPath'
import type { BlockKind, ShareTokenContext } from '@/lib/types'
import { PageView } from '@/features/editor/PageView'
import { DatabaseView } from '@/features/database'
import { DashboardView } from '@/features/dashboard'
import { GuestLinkExpired } from './GuestLinkExpired'
import { GuestNotFound } from './GuestNotFound'

type GuestStatus = 'loading' | 'ready' | 'expired' | 'notfound'

/**
 * Story 4.4 — chromeless, read-only guest surface mounted at
 * `/share/:token` (sibling of `/*`, PUBLIC, outside `<Layout>`). No
 * sidebar, no search palette, no auth redirect. Resolves the share
 * token's anchor + scope via `shareTokenContext`, then dispatches to
 * a read-only variant of the matching view:
 *   - page       → `<PageView readOnly />`
 *   - collection → `<DatabaseView readOnly />`
 *   - dashboard  → `<DashboardView wallMode />`
 *
 * The nested `/share/:token/block/:blockId` route renders an in-scope
 * descendant; an out-of-scope id 404s server-side → `<GuestNotFound>`.
 * Expiry / revocation mid-session → `<GuestLinkExpired>`.
 */
export function GuestView() {
  const { token, blockId } = useParams<{ token: string; blockId?: string }>()
  const navigate = useNavigate()
  const { t } = useTranslation(['guest', 'common'])
  const [status, setStatus] = useState<GuestStatus>('loading')
  const [context, setContext] = useState<ShareTokenContext | null>(null)
  const [target, setTarget] = useState<{ id: string; type: BlockKind } | null>(null)

  // Register the guest token for the lifetime of this surface so every
  // GraphQL / REST request carries it. The `onInvalid` callback flips
  // to the expired surface if any request 401s mid-session.
  useEffect(() => {
    if (!token) return
    registerGuestToken(token, () => setStatus('expired'))
    return () => registerGuestToken(null)
  }, [token])

  // Resolve the share context (anchor block id + type + scope).
  useEffect(() => {
    if (!token) return
    let cancelled = false
    setStatus('loading')
    setContext(null)
    setTarget(null)
    getShareTokenContext()
      .then((ctx) => {
        if (!cancelled) setContext(ctx)
      })
      .catch(() => {
        // Any failure to resolve the context means the link itself is
        // dead (invalid / expired / revoked) — show the expired surface.
        if (!cancelled) setStatus('expired')
      })
    return () => {
      cancelled = true
    }
  }, [token])

  // Resolve the render target: the anchor, or a nested in-scope block.
  useEffect(() => {
    if (!context) return
    let cancelled = false
    if (!blockId || blockId === context.objectId) {
      setTarget({ id: context.objectId, type: context.blockType })
      setStatus('ready')
      return
    }
    // Nested block — fetch to learn its type AND to let the backend
    // guest gate 404 an out-of-scope id (Gap #13 invisible denial).
    getBlockGql(blockId)
      .then((b) => {
        if (cancelled) return
        setTarget({ id: b.id, type: b.type })
        setStatus('ready')
      })
      .catch((e: unknown) => {
        if (cancelled) return
        if (e instanceof ApiError && e.code === 'INVALID_SHARE_TOKEN') {
          setStatus('expired')
        } else {
          // NOT_FOUND (out of scope) or anything else → not available.
          setStatus('notfound')
        }
      })
    return () => {
      cancelled = true
    }
  }, [context, blockId])

  const handleGuestNavigate = useCallback(
    (id: string) => {
      if (!token) return
      navigate(`/share/${token}/block/${id}`)
    },
    [navigate, token],
  )

  if (status === 'loading') {
    return (
      <div
        role="status"
        aria-busy="true"
        aria-label={t('view.loadingAriaLabel')}
        className="flex min-h-screen items-center justify-center text-sm text-muted-foreground"
        data-testid="guest-loading"
      >
        {t('common:status.loading')}
      </div>
    )
  }

  if (status === 'expired') return <GuestLinkExpired />
  if (status === 'notfound' || !target) return <GuestNotFound />

  return (
    <div className="flex min-h-screen flex-col">
      <header
        className="flex items-center justify-between border-b border-border bg-background px-4 py-2"
        data-testid="guest-banner"
      >
        {/* eslint-disable-next-line devotion/no-ui-literal -- product name, never translated */}
        <span className="text-sm font-semibold text-foreground">Devotion</span>
        <span className="text-xs text-muted-foreground">{t('view.banner')}</span>
      </header>
      <main className="flex flex-1 flex-col">
        <GuestBaseContext.Provider value={`/share/${token}`}>
        {target.type === 'dashboard' ? (
          <DashboardView wallMode readOnly blockId={target.id} />
        ) : target.type === 'collection' ? (
          <DatabaseView readOnly blockId={target.id} />
        ) : target.type === 'page' ? (
          <PageView readOnly blockId={target.id} onSelectPage={handleGuestNavigate} />
        ) : (
          <GuestNotFound />
        )}
        </GuestBaseContext.Provider>
      </main>
    </div>
  )
}
