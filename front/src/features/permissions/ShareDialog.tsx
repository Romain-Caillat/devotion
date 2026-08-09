import { useCallback, useEffect, useState } from 'react'
import { toast } from 'sonner'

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
import type { PermissionTuple, Relation, ShareLink } from '@/lib/types'

import { RoleBadge } from './RoleBadge'
import { useShareDialogPermissions } from './useShareDialogPermissions'

const HOUSEHOLD_NAME = 'foyer'

const GRANT_ROLES: { value: Relation; label: string }[] = [
  { value: 'editor', label: 'Editor — can edit' },
  { value: 'commenter', label: 'Commenter — can comment' },
  { value: 'viewer', label: 'Viewer — can view' },
]

// Story 4.4 — guest-link expiry presets (seconds). 48h is the default
// (matches PRD Journey 3). A custom date-time picker is deferred.
const EXPIRY_PRESETS: { value: string; label: string }[] = [
  { value: '3600', label: '1 hour' },
  { value: '86400', label: '24 hours' },
  { value: '172800', label: '48 hours' },
  { value: '604800', label: '7 days' },
  { value: '2592000', label: '30 days' },
]
const DEFAULT_EXPIRY = '172800'

function formatRelative(iso: string): string {
  const ts = new Date(iso).getTime()
  if (Number.isNaN(ts)) return iso
  const diffMs = ts - Date.now()
  const future = diffMs >= 0
  const mins = Math.round(Math.abs(diffMs) / 60000)
  const rel =
    mins < 60
      ? `${mins} min`
      : mins < 1440
        ? `${Math.round(mins / 60)} h`
        : `${Math.round(mins / 1440)} d`
  return future ? `in ${rel}` : `${rel} ago`
}

interface ShareDialogProps {
  open: boolean
  onOpenChange: (open: boolean) => void
  objectId: string
  /** Page / database / dashboard label used in the revoke-confirm copy. */
  objectKindLabel?: string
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
  const { data, loading, error, refetch } = useShareDialogPermissions(objectId, open)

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
      toast.success(`Sharing link created — expires ${formatRelative(out.expiresAt)}`)
      refetchShareLinks()
    } catch (err) {
      toast.error(
        err instanceof Error ? `Failed to create link: ${err.message}` : 'Failed to create link',
      )
    } finally {
      setLinkLoading(false)
    }
  }, [expiry, objectId, refetchShareLinks])

  const onCopyUrl = useCallback(() => {
    if (!generatedUrl) return
    void navigator.clipboard?.writeText(generatedUrl)
    toast.success('Link copied')
  }, [generatedUrl])

  const onConfirmRevokeLink = useCallback(async () => {
    if (!pendingLinkRevoke) return
    setLinkRevokeLoading(true)
    try {
      await revokeShareLink(pendingLinkRevoke.id)
      toast.success('Sharing link revoked')
      setPendingLinkRevoke(null)
      refetchShareLinks()
    } catch (err) {
      toast.error(
        err instanceof Error ? `Failed to revoke link: ${err.message}` : 'Failed to revoke link',
      )
    } finally {
      setLinkRevokeLoading(false)
    }
  }, [pendingLinkRevoke, refetchShareLinks])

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
      toast.success(`Shared with ${HOUSEHOLD_NAME} (Editor)`)
      void refetch()
    } catch (err) {
      toast.error(
        err instanceof Error ? `Failed to share with household: ${err.message}` : 'Failed to share',
      )
    } finally {
      setHouseholdLoading(false)
    }
  }, [objectId, refetch])

  const onGrantSpecificUser = useCallback(async () => {
    if (!grantUserId) {
      toast.error('Pick a user first')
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
      toast.success(`Shared with ${userLabel} (${labelForRelation(grantRelation)})`)
      setGrantUserId('')
      void refetch()
    } catch (err) {
      toast.error(err instanceof Error ? `Failed to share: ${err.message}` : 'Failed to share')
    } finally {
      setGrantLoading(false)
    }
  }, [grantRelation, grantUserId, objectId, refetch, users])

  const onConfirmRevoke = useCallback(async () => {
    if (!pendingRevoke) return
    setRevokeLoading(true)
    try {
      await revokePermission(pendingRevoke.id)
      toast.success(`Removed ${pendingRevoke.subjectLabel} from this ${objectKindLabel}`)
      setPendingRevoke(null)
      void refetch()
    } catch (err) {
      toast.error(err instanceof Error ? `Failed to revoke: ${err.message}` : 'Failed to revoke')
    } finally {
      setRevokeLoading(false)
    }
  }, [pendingRevoke, objectKindLabel, refetch])

  return (
    <>
      <Dialog open={open} onOpenChange={onOpenChange}>
        <DialogContent
          className="sm:max-w-lg"
          data-testid="share-dialog"
        >
          <DialogHeader>
            <DialogTitle>Share access</DialogTitle>
            <DialogDescription>
              Choose how others can see or edit this {objectKindLabel}.
            </DialogDescription>
          </DialogHeader>

          {/* Section 1 — Household preset */}
          <section className="border-t border-border pt-3">
            <h3 className="mb-2 text-sm font-semibold">Share with household</h3>
            <Button
              variant="default"
              size="sm"
              disabled={householdLoading}
              onClick={() => void onShareWithHousehold()}
              data-testid="share-household-button"
            >
              Add to {HOUSEHOLD_NAME}
            </Button>
          </section>

          {/* Section 2 — Specific user */}
          <section className="border-t border-border pt-3">
            <h3 className="mb-2 text-sm font-semibold">Add people</h3>
            <div className="flex flex-col gap-2 sm:flex-row sm:items-center">
              <label
                htmlFor="share-user-select"
                className="sr-only"
              >
                User
              </label>
              <Select value={grantUserId} onValueChange={(v) => setGrantUserId(v ?? '')}>
                <SelectTrigger
                  id="share-user-select"
                  className="flex-1"
                  data-testid="share-user-select"
                >
                  <SelectValue placeholder="Choose a person" />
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
                Role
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
                    <SelectItem key={r.value} value={r.value}>
                      {r.label}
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
                Share
              </Button>
            </div>
          </section>

          {/* Section 3 — Guest sharing link (Story 4.4) */}
          <section className="border-t border-border pt-3" data-testid="share-link-section">
            <h3 className="mb-2 text-sm font-semibold">Share via link</h3>
            <p className="mb-2 text-xs text-muted-foreground">
              Shares this {objectKindLabel} and everything inside it, read-only. No account
              needed.
            </p>
            <div className="flex flex-col gap-2 sm:flex-row sm:items-center">
              <label htmlFor="share-expiry-select" className="sr-only">
                Link expiry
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
                      {p.label}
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
                Generate link
              </Button>
            </div>
            {generatedUrl && (
              <div
                className="mt-2 flex flex-col gap-2 sm:flex-row sm:items-center"
                data-testid="share-generated-link"
              >
                <Input readOnly value={generatedUrl} className="flex-1" aria-label="Sharing link" />
                <Button
                  variant="ghost"
                  size="sm"
                  onClick={onCopyUrl}
                  data-testid="share-copy-link-button"
                >
                  Copy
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
                      Expires {formatRelative(link.expiresAt)} · last used{' '}
                      {link.lastUsedAt ? formatRelative(link.lastUsedAt) : 'never'}
                    </span>
                    <Button
                      variant="ghost"
                      size="sm"
                      onClick={() => setPendingLinkRevoke(link)}
                      data-testid={`share-link-revoke-${link.id}`}
                    >
                      Revoke
                    </Button>
                  </li>
                ))}
              </ul>
            )}
          </section>

          {/* Access list */}
          <section className="border-t border-border pt-3">
            <h3 className="mb-2 text-sm font-semibold">Current access</h3>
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
                <p>Could not load access list.</p>
                <Button
                  variant="ghost"
                  size="sm"
                  onClick={() => void refetch()}
                  className="mt-1"
                >
                  Retry
                </Button>
              </div>
            )}
            {data && data.length === 0 && (
              <p
                className="text-sm text-muted-foreground"
                data-testid="share-access-empty"
              >
                Only you can see this. Add household or someone specific to share.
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
                      <span className="text-sm font-medium">{row.subjectLabel}</span>
                      <RoleBadge relation={row.relation} />
                    </div>
                    <Button
                      variant="ghost"
                      size="sm"
                      onClick={() => setPendingRevoke(row)}
                      data-testid={`share-revoke-${row.id}`}
                    >
                      Revoke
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
            <AlertDialogTitle>Remove access?</AlertDialogTitle>
            <AlertDialogDescription>
              {pendingRevoke
                ? `${pendingRevoke.subjectLabel} will lose ${labelForRelation(pendingRevoke.relation)} access to this ${objectKindLabel}. Cascade: any access ${pendingRevoke.subjectLabel} granted to others on this ${objectKindLabel} will also be removed.`
                : ''}
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel disabled={revokeLoading}>Cancel</AlertDialogCancel>
            <AlertDialogAction
              disabled={revokeLoading}
              onClick={(e) => {
                e.preventDefault()
                void onConfirmRevoke()
              }}
              data-testid="share-revoke-confirm-action"
            >
              Remove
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
            <AlertDialogTitle>Revoke this link?</AlertDialogTitle>
            <AlertDialogDescription>
              Anyone holding it will immediately lose access.
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel disabled={linkRevokeLoading}>Cancel</AlertDialogCancel>
            <AlertDialogAction
              disabled={linkRevokeLoading}
              onClick={(e) => {
                e.preventDefault()
                void onConfirmRevokeLink()
              }}
              data-testid="share-link-revoke-confirm-action"
            >
              Revoke
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </>
  )
}

function labelForRelation(r: Relation): string {
  switch (r) {
    case 'viewer':
      return 'Viewer'
    case 'commenter':
      return 'Commenter'
    case 'editor':
      return 'Editor'
    case 'admin':
      return 'Admin'
    case 'owner':
      return 'Owner'
  }
}

/** Idempotent household helper — exposed to non-dialog callers that need
 * to refer to the canonical name without importing the constant from
 * the dialog body. */
export { HOUSEHOLD_NAME }
