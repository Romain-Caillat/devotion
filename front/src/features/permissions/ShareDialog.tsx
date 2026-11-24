import { useCallback, useEffect, useState } from 'react'
import { toast } from 'sonner'
import { useTranslation } from 'react-i18next'
import type { TFunction } from 'i18next'

import {
  AlertDialog,
  AlertDialogAction,
  AlertDialogCancel,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogTitle,
} from '@/components/ui/alert-dialog'
import { Button } from '@/components/ui/button'
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog'
import { Input } from '@/components/ui/input'
import { Skeleton } from '@/components/ui/skeleton'
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from '@/components/ui/select'
import {
  createHouseholdGroup,
  createShareLink,
  grantPermission,
  listShareLinks,
  listUsers,
  revokePermission,
  revokeShareLink,
  type HouseholdGroupOutput,
  type UserSummary,
} from '@/lib/api'
import { errorText } from '@/features/settings/errorText'
import { formatRelativeTime } from '@/lib/format'
import type { PermissionTuple, Relation, ShareLink } from '@/lib/types'

import { AgentShareSection, accessRowName } from '@/features/agents/AgentShareSection'
import { refreshAgentAccess, useAgentAccess } from '@/features/agents/agentAccess'

import { RoleBadge, roleName, roleWithAbility } from './RoleBadge'
import { useShareDialogPermissions } from './useShareDialogPermissions'

const HOUSEHOLD_NAME = 'foyer'

const GRANT_ROLES: Relation[] = ['editor', 'commenter', 'viewer']

// Story 4.4 — guest-link expiry presets (seconds). 48h is the default
// (matches PRD Journey 3). A custom date-time picker is deferred.
const EXPIRY_PRESETS: { value: string; hours?: number; days?: number }[] = [
  { value: '3600', hours: 1 },
  { value: '86400', hours: 24 },
  { value: '172800', hours: 48 },
  { value: '604800', days: 7 },
  { value: '2592000', days: 30 },
]
const DEFAULT_EXPIRY = '172800'

function expiryLabel(preset: (typeof EXPIRY_PRESETS)[number], t: TFunction<'permissions'>): string {
  return preset.days
    ? t('link.days', { count: preset.days })
    : t('link.hours', { count: preset.hours ?? 0 })
}

/** "in 2 days" / "5 minutes ago", or the raw text when unreadable. */
function relative(iso: string): string {
  return Number.isNaN(new Date(iso).getTime()) ? iso : formatRelativeTime(iso)
}

/** What the dialog is about, as the words that follow "this". */
type ObjectKind = 'page' | 'database' | 'dashboard' | 'view'

function thisObject(kind: ObjectKind, t: TFunction<'permissions'>): string {
  switch (kind) {
    case 'page':
      return t('objects.page')
    case 'database':
      return t('objects.database')
    case 'dashboard':
      return t('objects.dashboard')
    case 'view':
      return t('objects.view')
  }
}

interface ShareDialogProps {
  open: boolean
  onOpenChange: (open: boolean) => void
  objectId: string
  /** What is shared, named in the dialog's sentences. */
  objectKindLabel?: ObjectKind
}

/**
 * Story 4.3 — `<ShareDialog>` UI surface. Three sections (Household preset,
 * Specific user, Link placeholder for Story 4.4) + the current access list
 * with per-row revoke flow.
 */
export function ShareDialog({
  open,
  onOpenChange,
  objectId,
  objectKindLabel = 'page',
}: ShareDialogProps) {
  const { t } = useTranslation(['permissions', 'common'])
  const { t: ta } = useTranslation('agents')
  const { data, loading, error, refetch } = useShareDialogPermissions(objectId, open)
  // intelligence/share-with-agents — the person's two Claudes.
  const agents = useAgentAccess()
  const nameOf = (row: PermissionTuple) => accessRowName(row, agents, ta)
  const object = thisObject(objectKindLabel, t)

  const [householdLoading, setHouseholdLoading] = useState(false)
  const [grantUserId, setGrantUserId] = useState<string>('')
  const [grantRelation, setGrantRelation] = useState<Relation>('editor')
  const [grantLoading, setGrantLoading] = useState(false)
  const [users, setUsers] = useState<UserSummary[]>([])
  const [pendingRevoke, setPendingRevoke] = useState<PermissionTuple | null>(null)
  const [revokeLoading, setRevokeLoading] = useState(false)

  // Story 4.4 — guest-link state.
  const [expiry, setExpiry] = useState<string>(DEFAULT_EXPIRY)
  const [linkLoading, setLinkLoading] = useState(false)
  const [generatedUrl, setGeneratedUrl] = useState<string | null>(null)
  const [shareLinks, setShareLinks] = useState<ShareLink[]>([])
  const [pendingLinkRevoke, setPendingLinkRevoke] = useState<ShareLink | null>(null)
  const [linkRevokeLoading, setLinkRevokeLoading] = useState(false)

  const refetchShareLinks = useCallback(() => {
    void listShareLinks(objectId)
      .then(setShareLinks)
      .catch(() => {
        // Non-blocking — the active-links list stays empty on failure.
      })
  }, [objectId])

  useEffect(() => {
    if (!open) return
    let cancelled = false
    void listUsers()
      .then((u) => {
        if (!cancelled) setUsers(u)
      })
      .catch(() => {
        // Non-blocking — the specific-user section will show an empty
        // picker if listUsers fails. Toast is surfaced when the user
        // tries to grant with no selection.
      })
    return () => {
      cancelled = true
    }
  }, [open])

  // Story 4.4 — load active links + reset the one-time URL on open.
  useEffect(() => {
    if (!open) {
      setGeneratedUrl(null)
      return
    }
    refetchShareLinks()
  }, [open, refetchShareLinks])

  const onGenerateLink = useCallback(async () => {
    setLinkLoading(true)
    try {
      const out = await createShareLink({
        objectId,
        expiresInSeconds: Number(expiry),
      })
      setGeneratedUrl(out.url)
      toast.success(t('link.created', { when: relative(out.expiresAt) }))
      refetchShareLinks()
    } catch (err) {
      toast.error(errorText(err, 'permissions', t('link.createFailed')))
    } finally {
      setLinkLoading(false)
    }
  }, [expiry, objectId, refetchShareLinks, t])

  const onCopyUrl = useCallback(() => {
    if (!generatedUrl) return
    void navigator.clipboard?.writeText(generatedUrl)
    toast.success(t('common:status.linkCopied'))
  }, [generatedUrl, t])

  const onConfirmRevokeLink = useCallback(async () => {
    if (!pendingLinkRevoke) return
    setLinkRevokeLoading(true)
    try {
      await revokeShareLink(pendingLinkRevoke.id)
      toast.success(t('link.revoked'))
      setPendingLinkRevoke(null)
      refetchShareLinks()
    } catch (err) {
      toast.error(errorText(err, 'permissions', t('link.revokeFailed')))
    } finally {
      setLinkRevokeLoading(false)
    }
  }, [pendingLinkRevoke, refetchShareLinks, t])

  const onShareWithHousehold = useCallback(async () => {
    setHouseholdLoading(true)
    try {
      const group: HouseholdGroupOutput = await createHouseholdGroup()
      await grantPermission({
        objectId,
        relation: 'editor',
        subjectType: 'group',
        subjectId: group.id,
      })
      toast.success(t('household.shared', { name: HOUSEHOLD_NAME, role: roleName('editor', t) }))
      void refetch()
    } catch (err) {
      toast.error(errorText(err, 'permissions', t('household.failed')))
    } finally {
      setHouseholdLoading(false)
    }
  }, [objectId, refetch, t])

  const onGrantSpecificUser = useCallback(async () => {
    if (!grantUserId) {
      toast.error(t('people.pickFirst'))
      return
    }
    setGrantLoading(true)
    try {
      await grantPermission({
        objectId,
        relation: grantRelation,
        subjectType: 'user',
        subjectId: grantUserId,
      })
      const userLabel = users.find((u) => u.id === grantUserId)?.email ?? grantUserId
      toast.success(t('people.shared', { name: userLabel, role: roleName(grantRelation, t) }))
      setGrantUserId('')
      void refetch()
    } catch (err) {
      toast.error(errorText(err, 'permissions', t('people.failed')))
    } finally {
      setGrantLoading(false)
    }
  }, [grantRelation, grantUserId, objectId, refetch, users, t])

  const onConfirmRevoke = useCallback(async () => {
    if (!pendingRevoke) return
    setRevokeLoading(true)
    try {
      await revokePermission(pendingRevoke.id)
      toast.success(t('access.removed', { name: accessRowName(pendingRevoke, agents, ta), object }))
      setPendingRevoke(null)
      void refetch()
      if (pendingRevoke.subjectType === 'agent') void refreshAgentAccess()
    } catch (err) {
      toast.error(errorText(err, 'permissions', t('access.removeFailed')))
    } finally {
      setRevokeLoading(false)
    }
  }, [pendingRevoke, object, refetch, t, agents, ta])

  return (
    <>
      <Dialog open={open} onOpenChange={onOpenChange}>
        <DialogContent
          className="sm:max-w-lg"
          data-testid="share-dialog"
        >
          <DialogHeader>
            <DialogTitle>{t('dialog.title')}</DialogTitle>
            <DialogDescription>{t('dialog.intro', { object })}</DialogDescription>
          </DialogHeader>

          {/* Section 1 — Household preset */}
          <section className="border-t border-border pt-3">
            <h3 className="mb-2 text-sm font-semibold">{t('household.title')}</h3>
            <Button
              variant="default"
              size="sm"
              disabled={householdLoading}
              onClick={() => void onShareWithHousehold()}
              data-testid="share-household-button"
            >
              {t('household.add', { name: HOUSEHOLD_NAME })}
            </Button>
          </section>

          {/* Section 2 — Specific user */}
          <section className="border-t border-border pt-3">
            <h3 className="mb-2 text-sm font-semibold">{t('people.title')}</h3>
            <div className="flex flex-col gap-2 sm:flex-row sm:items-center">
              <label
                htmlFor="share-user-select"
                className="sr-only"
              >
                {t('people.userLabel')}
              </label>
              <Select value={grantUserId} onValueChange={(v) => setGrantUserId(v ?? '')}>
                <SelectTrigger
                  id="share-user-select"
                  className="flex-1"
                  data-testid="share-user-select"
                >
                  <SelectValue placeholder={t('people.userPlaceholder')} />
                </SelectTrigger>
                <SelectContent>
                  {users.map((u) => (
                    <SelectItem key={u.id} value={u.id}>
                      {u.email}
                    </SelectItem>
                  ))}
                </SelectContent>
              </Select>
              <label
                htmlFor="share-role-select"
                className="sr-only"
              >
                {t('people.roleLabel')}
              </label>
              <Select
                value={grantRelation}
                onValueChange={(v) => setGrantRelation(v as Relation)}
              >
                <SelectTrigger
                  id="share-role-select"
                  className="w-full sm:w-44"
                  data-testid="share-role-select"
                >
                  <SelectValue />
                </SelectTrigger>
                <SelectContent>
                  {GRANT_ROLES.map((r) => (
                    <SelectItem key={r} value={r}>
                      {roleWithAbility(r, t)}
                    </SelectItem>
                  ))}
                </SelectContent>
              </Select>
              <Button
                variant="default"
                size="sm"
                disabled={grantLoading || !grantUserId}
                onClick={() => void onGrantSpecificUser()}
                data-testid="share-grant-button"
              >
                {t('people.share')}
              </Button>
            </div>
          </section>

          <AgentShareSection objectId={objectId} access={agents} onShared={() => void refetch()} />

          {/* Section 3 — Guest sharing link (Story 4.4) */}
          <section className="border-t border-border pt-3" data-testid="share-link-section">
            <h3 className="mb-2 text-sm font-semibold">{t('link.title')}</h3>
            <p className="mb-2 text-xs text-muted-foreground">{t('link.intro', { object })}</p>
            <div className="flex flex-col gap-2 sm:flex-row sm:items-center">
              <label htmlFor="share-expiry-select" className="sr-only">
                {t('link.expiryLabel')}
              </label>
              <Select value={expiry} onValueChange={(v) => setExpiry(v ?? DEFAULT_EXPIRY)}>
                <SelectTrigger
                  id="share-expiry-select"
                  className="w-full sm:w-40"
                  data-testid="share-expiry-select"
                >
                  <SelectValue />
                </SelectTrigger>
                <SelectContent>
                  {EXPIRY_PRESETS.map((p) => (
                    <SelectItem key={p.value} value={p.value}>
                      {expiryLabel(p, t)}
                    </SelectItem>
                  ))}
                </SelectContent>
              </Select>
              <Button
                variant="default"
                size="sm"
                disabled={linkLoading}
                onClick={() => void onGenerateLink()}
                data-testid="share-generate-link-button"
              >
                {t('link.generate')}
              </Button>
            </div>
            {generatedUrl && (
              <div
                className="mt-2 flex flex-col gap-2 sm:flex-row sm:items-center"
                data-testid="share-generated-link"
              >
                <Input readOnly value={generatedUrl} className="flex-1" aria-label={t('link.urlLabel')} />
                <Button
                  variant="ghost"
                  size="sm"
                  onClick={onCopyUrl}
                  data-testid="share-copy-link-button"
                >
                  {t('common:actions.copy')}
                </Button>
              </div>
            )}
            {shareLinks.length > 0 && (
              <ul className="mt-3 space-y-2" data-testid="share-links-list">
                {shareLinks.map((link) => (
                  <li
                    key={link.id}
                    className="flex items-center justify-between gap-2 rounded-md border border-border bg-card px-2 py-1 text-xs"
                  >
                    <span className="text-muted-foreground">
                      {link.lastUsedAt
                        ? t('link.row', {
                            expires: relative(link.expiresAt),
                            used: relative(link.lastUsedAt),
                          })
                        : t('link.rowNeverUsed', { expires: relative(link.expiresAt) })}
                    </span>
                    <Button
                      variant="ghost"
                      size="sm"
                      onClick={() => setPendingLinkRevoke(link)}
                      data-testid={`share-link-revoke-${link.id}`}
                    >
                      {t('common:actions.revoke')}
                    </Button>
                  </li>
                ))}
              </ul>
            )}
          </section>

          {/* Access list */}
          <section className="border-t border-border pt-3">
            <h3 className="mb-2 text-sm font-semibold">{t('access.title')}</h3>
            {loading && (
              <div className="space-y-2" data-testid="share-access-loading">
                <Skeleton className="h-8 w-full" />
                <Skeleton className="h-8 w-full" />
              </div>
            )}
            {error && (
              <div
                role="alert"
                className="rounded-md border border-destructive/40 bg-destructive/10 p-2 text-sm text-destructive"
                data-testid="share-access-error"
              >
                <p>{t('access.loadFailed')}</p>
                <Button
                  variant="ghost"
                  size="sm"
                  onClick={() => void refetch()}
                  className="mt-1"
                >
                  {t('common:actions.retry')}
                </Button>
              </div>
            )}
            {data && data.length === 0 && (
              <p
                className="text-sm text-muted-foreground"
                data-testid="share-access-empty"
              >
                {t('access.empty')}
              </p>
            )}
            {data && data.length > 0 && (
              <ul className="space-y-2" data-testid="share-access-list">
                {data.map((row) => (
                  <li
                    key={row.id}
                    className="flex items-center justify-between gap-2 rounded-md border border-border bg-card px-2 py-1"
                  >
                    <div className="flex flex-col gap-0.5">
                      <span className="text-sm font-medium">{nameOf(row)}</span>
                      <RoleBadge relation={row.relation} />
                    </div>
                    <Button
                      variant="ghost"
                      size="sm"
                      onClick={() => setPendingRevoke(row)}
                      data-testid={`share-revoke-${row.id}`}
                    >
                      {t('access.revoke')}
                    </Button>
                  </li>
                ))}
              </ul>
            )}
          </section>
        </DialogContent>
      </Dialog>

      <AlertDialog
        open={pendingRevoke !== null}
        onOpenChange={(o) => {
          if (!o) setPendingRevoke(null)
        }}
      >
        <AlertDialogContent data-testid="share-revoke-confirm">
          <AlertDialogHeader>
            <AlertDialogTitle>{t('access.confirmTitle')}</AlertDialogTitle>
            <AlertDialogDescription>
              {pendingRevoke
                ? t('access.confirmBody', {
                    name: nameOf(pendingRevoke),
                    role: roleName(pendingRevoke.relation, t),
                    object,
                  })
                : ''}
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel disabled={revokeLoading}>{t('common:actions.cancel')}</AlertDialogCancel>
            <AlertDialogAction
              disabled={revokeLoading}
              onClick={(e) => {
                e.preventDefault()
                void onConfirmRevoke()
              }}
              data-testid="share-revoke-confirm-action"
            >
              {t('common:actions.remove')}
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>

      {/* Story 4.4 — guest-link revoke confirm. */}
      <AlertDialog
        open={pendingLinkRevoke !== null}
        onOpenChange={(o) => {
          if (!o) setPendingLinkRevoke(null)
        }}
      >
        <AlertDialogContent data-testid="share-link-revoke-confirm">
          <AlertDialogHeader>
            <AlertDialogTitle>{t('link.confirmTitle')}</AlertDialogTitle>
            <AlertDialogDescription>{t('link.confirmBody')}</AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel disabled={linkRevokeLoading}>{t('common:actions.cancel')}</AlertDialogCancel>
            <AlertDialogAction
              disabled={linkRevokeLoading}
              onClick={(e) => {
                e.preventDefault()
                void onConfirmRevokeLink()
              }}
              data-testid="share-link-revoke-confirm-action"
            >
              {t('common:actions.revoke')}
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </>
  )
}

/** Idempotent household helper — exposed to non-dialog callers that need
 * to refer to the canonical name without importing the constant from
 * the dialog body. */
export { HOUSEHOLD_NAME }
