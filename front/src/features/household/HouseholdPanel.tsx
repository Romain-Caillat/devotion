import { useCallback, useEffect, useState, type FormEvent } from 'react'
import { useTranslation } from 'react-i18next'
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
import { Input } from '@/components/ui/input'
import { ItemMenuItem } from '@/components/ui/item-menu'
import {
  ApiError,
  inviteHouseholdMember,
  listHouseholdInvitations,
  listHouseholdAccounts,
  removeHouseholdAccount,
  withdrawHouseholdInvitation,
  type HouseholdInvitation,
  type HouseholdAccount,
} from '@/lib/api'
import { useAuth } from '@/lib/auth'
import { apiErrorMessage } from '@/lib/errorMessages'
import { formatDate } from '@/lib/format'
import { SettingsItemRow } from '@/features/settings/SettingsItemRow'
import { ApproveMemberDialog } from './ApproveMemberDialog'

/** How often an administrator's screen looks for new join requests. */
export const INVITATIONS_POLL_MS = 5000

type Screen = { kind: 'list' } | { kind: 'add' } | { kind: 'link'; name: string; url: string }

function memberName(m: HouseholdAccount): string {
  return m.name?.trim() || m.email
}

/**
 * access/manage-household — the household as a Settings section. Every
 * member sees who is in it. An administrator also adds a person (which
 * gives a one-time link to send), withdraws open invitations, lets a
 * person in by typing the number their device shows and passing a
 * passkey check, and removes members. The server is the judge of every
 * action; the admin controls only spare others a 403.
 */
export function HouseholdPanel() {
  const { t } = useTranslation(['household', 'common'])
  const { user } = useAuth()
  const [members, setMembers] = useState<HouseholdAccount[] | null>(null)
  const [invitations, setInvitations] = useState<HouseholdInvitation[]>([])
  const [loadError, setLoadError] = useState(false)
  const [screen, setScreen] = useState<Screen>({ kind: 'list' })
  const [pendingRemove, setPendingRemove] = useState<HouseholdAccount | null>(null)
  const [removing, setRemoving] = useState(false)
  const [approving, setApproving] = useState<HouseholdInvitation | null>(null)

  const isAdmin = Boolean(members?.find((m) => m.id === user?.id)?.isAdmin)

  const loadMembers = useCallback(() => {
    listHouseholdAccounts()
      .then((list) => {
        setMembers(list)
        setLoadError(false)
      })
      .catch(() => setLoadError(true))
  }, [])

  const loadInvitations = useCallback(() => {
    listHouseholdInvitations()
      .then(setInvitations)
      .catch(() => {
        // Offline for a moment: the next tick tries again.
      })
  }, [])

  useEffect(loadMembers, [loadMembers])

  // The administrator usually sits on this screen while the person
  // registers their passkey: keep looking for the request.
  useEffect(() => {
    if (!isAdmin) return
    loadInvitations()
    const timer = setInterval(() => {
      if (typeof document === 'undefined' || document.visibilityState !== 'hidden') loadInvitations()
    }, INVITATIONS_POLL_MS)
    return () => clearInterval(timer)
  }, [isAdmin, loadInvitations])

  const confirmRemove = async () => {
    if (!pendingRemove) return
    setRemoving(true)
    try {
      await removeHouseholdAccount(pendingRemove.id)
      toast.success(t('remove.removed', { name: memberName(pendingRemove) }))
      setPendingRemove(null)
      loadMembers()
    } catch (e) {
      toast.error(apiErrorMessage(e, 'household') ?? t('remove.failed'))
    } finally {
      setRemoving(false)
    }
  }

  const withdraw = async (inv: HouseholdInvitation) => {
    try {
      await withdrawHouseholdInvitation(inv.id)
      toast.success(t('invitations.withdrawn'))
    } catch (e) {
      if (!(e instanceof ApiError && e.status === 404)) {
        toast.error(apiErrorMessage(e, 'household') ?? t('invitations.withdrawFailed'))
      }
    }
    loadInvitations()
  }

  if (loadError && !members) {
    return (
      <div className="flex flex-col items-start gap-2">
        <p role="alert" className="text-destructive">
          {t('panel.loadFailed')}
        </p>
        <Button variant="outline" size="sm" onClick={loadMembers}>
          {t('panel.retry')}
        </Button>
      </div>
    )
  }
  if (!members) return <p className="text-muted-foreground">{t('status.loading', { ns: 'common' })}</p>

  return (
    <div className="flex flex-col gap-4">
      <p className="text-sm text-muted-foreground">{t('panel.intro')}</p>

      <div className="flex flex-col gap-2">
        <h4 className="font-medium">{t('members.title')}</h4>
        <ul className="flex flex-col gap-2" aria-label={t('members.title')}>
          {members.map((m) => (
            <MemberRow
              key={m.id}
              member={m}
              isSelf={m.id === user?.id}
              canRemove={isAdmin && m.id !== user?.id}
              onRemove={() => setPendingRemove(m)}
            />
          ))}
        </ul>
      </div>

      {isAdmin && invitations.length > 0 && (
        <div className="flex flex-col gap-2">
          <h4 className="font-medium">{t('invitations.title')}</h4>
          <ul className="flex flex-col gap-2" aria-label={t('invitations.title')}>
            {invitations.map((inv) => (
              <InvitationRow
                key={inv.id}
                invitation={inv}
                onApprove={() => setApproving(inv)}
                onWithdraw={() => void withdraw(inv)}
              />
            ))}
          </ul>
        </div>
      )}

      {isAdmin &&
        (screen.kind === 'link' ? (
          <InvitationLink name={screen.name} url={screen.url} onDone={() => setScreen({ kind: 'list' })} />
        ) : screen.kind === 'add' ? (
          <AddPersonForm
            onCancel={() => setScreen({ kind: 'list' })}
            onCreated={(name, url) => {
              setScreen({ kind: 'link', name, url })
              loadInvitations()
            }}
          />
        ) : (
          <div>
            <Button size="sm" onClick={() => setScreen({ kind: 'add' })}>
              {t('add.open')}
            </Button>
          </div>
        ))}

      {approving && (
        <ApproveMemberDialog
          invitation={approving}
          onClose={() => {
            setApproving(null)
            loadInvitations()
            loadMembers()
          }}
        />
      )}

      <AlertDialog
        open={pendingRemove !== null}
        onOpenChange={(open) => !open && !removing && setPendingRemove(null)}
      >
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>
              {pendingRemove && t('remove.title', { name: memberName(pendingRemove) })}
            </AlertDialogTitle>
            <AlertDialogDescription>{t('remove.lost')}</AlertDialogDescription>
            <AlertDialogDescription>{t('remove.moved')}</AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel disabled={removing}>{t('remove.cancel')}</AlertDialogCancel>
            <AlertDialogAction onClick={() => void confirmRemove()} disabled={removing}>
              {removing ? t('remove.removing') : t('remove.confirm')}
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </div>
  )
}

function MemberRow({
  member,
  isSelf,
  canRemove,
  onRemove,
}: {
  member: HouseholdAccount
  isSelf: boolean
  canRemove: boolean
  onRemove: () => void
}) {
  const { t } = useTranslation(['household', 'common'])
  const name = memberName(member)
  const copyEmail = () => {
    void navigator.clipboard?.writeText(member.email)
    toast.success(t('members.emailCopied'))
  }
  return (
    <SettingsItemRow
      name={isSelf ? t('members.you', { name }) : name}
      detail={
        <>
          {member.name?.trim() && <span className="block">{member.email}</span>}
          {t('members.joined', {
            role: member.isAdmin ? t('members.admin') : t('members.member'),
            date: formatDate(member.joinedAt),
          })}
        </>
      }
      primary={
        canRemove && (
          <Button variant="ghost" size="sm" onClick={onRemove}>
            {t('members.remove')}
          </Button>
        )
      }
      menuItems={
        <>
          <ItemMenuItem onClick={copyEmail}>{t('members.copyEmail')}</ItemMenuItem>
          {canRemove && <ItemMenuItem onClick={onRemove}>{t('members.remove')}</ItemMenuItem>}
        </>
      }
    />
  )
}

function InvitationRow({
  invitation,
  onApprove,
  onWithdraw,
}: {
  invitation: HouseholdInvitation
  onApprove: () => void
  onWithdraw: () => void
}) {
  const { t } = useTranslation(['household', 'common'])
  const requested = invitation.state === 'requested'
  const detail =
    invitation.state === 'invited'
      ? t('invitations.invited', {
          date: formatDate(invitation.createdAt),
          expires: formatDate(invitation.codeExpiresAt),
        })
      : invitation.state === 'code_expired'
        ? t('invitations.codeExpired')
        : requested
          ? t('invitations.requested', { description: invitation.description ?? '' })
          : t('invitations.requestExpired')
  return (
    <SettingsItemRow
      name={invitation.name}
      detail={
        <>
          <span className="block">{invitation.email}</span>
          {detail}
        </>
      }
      primary={
        <>
          {requested && (
            <Button size="sm" onClick={onApprove}>
              {t('invitations.approve')}
            </Button>
          )}
          <Button variant="ghost" size="sm" onClick={onWithdraw}>
            {t('invitations.withdraw')}
          </Button>
        </>
      }
      menuItems={
        <>
          {requested && <ItemMenuItem onClick={onApprove}>{t('invitations.approve')}</ItemMenuItem>}
          <ItemMenuItem onClick={onWithdraw}>{t('invitations.withdraw')}</ItemMenuItem>
        </>
      }
    />
  )
}

function AddPersonForm({
  onCancel,
  onCreated,
}: {
  onCancel: () => void
  onCreated: (name: string, url: string) => void
}) {
  const { t } = useTranslation(['household', 'common'])
  const [name, setName] = useState('')
  const [email, setEmail] = useState('')
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string | null>(null)

  const submit = async (e: FormEvent) => {
    e.preventDefault()
    if (!name.trim() || !email.trim()) {
      setError(t('add.nameRequired'))
      return
    }
    setBusy(true)
    setError(null)
    try {
      const created = await inviteHouseholdMember(name.trim(), email.trim())
      onCreated(created.invitation.name, created.joinUrl)
    } catch (err) {
      const known = apiErrorMessage(err, 'household')
      setError(known ?? (err instanceof ApiError && err.status === 400 ? t('add.invalid') : t('add.failed')))
    } finally {
      setBusy(false)
    }
  }

  return (
    <form className="flex flex-col gap-3 rounded-md border border-border p-3" onSubmit={submit} noValidate>
      <label className="flex flex-col gap-1">
        <span className="font-medium">{t('add.name')}</span>
        <Input value={name} onChange={(e) => setName(e.target.value)} maxLength={80} autoFocus />
      </label>
      <label className="flex flex-col gap-1">
        <span className="font-medium">{t('add.email')}</span>
        <Input type="email" value={email} onChange={(e) => setEmail(e.target.value)} autoComplete="off" />
      </label>
      {error && (
        <p role="alert" className="text-destructive">
          {error}
        </p>
      )}
      <div className="flex justify-end gap-2">
        <Button type="button" variant="ghost" size="sm" onClick={onCancel} disabled={busy}>
          {t('add.cancel')}
        </Button>
        <Button type="submit" size="sm" disabled={busy}>
          {busy ? t('add.submitting') : t('add.submit')}
        </Button>
      </div>
    </form>
  )
}

function InvitationLink({ name, url, onDone }: { name: string; url: string; onDone: () => void }) {
  const { t } = useTranslation(['household', 'common'])
  const copy = () => {
    void navigator.clipboard?.writeText(url)
    toast.success(t('common:status.linkCopied'))
  }
  return (
    <div className="flex flex-col gap-2 rounded-md border border-border p-3" data-testid="household-join-link">
      <p className="font-medium">{t('link.title', { name })}</p>
      <p className="text-sm text-muted-foreground">{t('link.hint')}</p>
      <div className="flex items-center gap-2">
        <Input readOnly value={url} onFocus={(e) => e.currentTarget.select()} aria-label={t('link.title', { name })} />
        <Button variant="outline" size="sm" onClick={copy}>
          {t('common:actions.copy')}
        </Button>
      </div>
      <div className="flex justify-end">
        <Button size="sm" onClick={onDone}>
          {t('common:actions.done')}
        </Button>
      </div>
    </div>
  )
}
