import { useState } from 'react'
import { useTranslation } from 'react-i18next'
import { toast } from 'sonner'
import { LogOut, Settings, UserRoundCog } from 'lucide-react'
import { useAuth } from '@/lib/auth'
import { hasUnsentChanges, trySendingUnsentChanges } from '@/lib/unsentChanges'
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuGroup,
  DropdownMenuItem,
  DropdownMenuLabel,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu'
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

interface AccountMenuProps {
  onOpenSettings: () => void
  /** The settings screen is the current one. */
  settingsActive?: boolean
}

type Leaving = { switchAccount: boolean }

/**
 * access/account-menu — the signed-in person, pinned at the bottom of
 * the sidebar (and of the phone drawer). A click opens: their email,
 * Settings, Switch account, Sign out.
 *
 * Leaving first gives waiting edits a moment to reach the server; what
 * still has not is announced before signing out (it stays on this
 * device and goes out at the account's next sign-in here).
 */
export function AccountMenu({ onOpenSettings, settingsActive = false }: AccountMenuProps) {
  const { t } = useTranslation(['sidebar', 'common'])
  const { user, logout } = useAuth()
  const [busy, setBusy] = useState(false)
  const [confirm, setConfirm] = useState<Leaving | null>(null)
  if (!user) return null
  const shown = user.name?.trim() || user.email
  const initial = shown.charAt(0).toUpperCase()

  // The server must end the session (it alone clears the sign-in
  // cookie): if it cannot be reached, stay signed in and say so.
  const signOut = async (how: Leaving) => {
    setBusy(true)
    try {
      await logout(how)
    } catch {
      setBusy(false)
      toast.error(t('account.signOutFailed'))
    }
  }

  const leave = async (how: Leaving) => {
    setBusy(true)
    await trySendingUnsentChanges()
    if (hasUnsentChanges()) {
      setBusy(false)
      setConfirm(how)
      return
    }
    await signOut(how)
  }

  return (
    <div className="border-t border-border p-2">
      <DropdownMenu>
        <DropdownMenuTrigger
          aria-label={t('account.menuLabel', { name: shown })}
          aria-busy={busy || undefined}
          disabled={busy}
          className={`flex w-full items-center gap-2 rounded-md px-2 py-1.5 text-left text-sm hover:bg-sidebar-accent/50 focus:outline-none focus-visible:ring-1 focus-visible:ring-ring disabled:opacity-60 pointer-coarse:min-h-11 ${
            settingsActive ? 'bg-sidebar-accent text-sidebar-accent-foreground' : ''
          }`}
        >
          <span
            aria-hidden
            className="flex size-6 shrink-0 items-center justify-center rounded-full bg-primary text-xs font-semibold text-primary-foreground"
          >
            {initial}
          </span>
          <span className="truncate">{shown}</span>
        </DropdownMenuTrigger>
        <DropdownMenuContent sheet side="top" align="start" className="min-w-56">
          <DropdownMenuGroup>
            <DropdownMenuLabel className="truncate">{user.email}</DropdownMenuLabel>
          </DropdownMenuGroup>
          <DropdownMenuSeparator />
          <DropdownMenuItem onClick={onOpenSettings}>
            <Settings size={14} className="mr-2" aria-hidden />
            {t('account.settings')}
          </DropdownMenuItem>
          <DropdownMenuItem onClick={() => void leave({ switchAccount: true })}>
            <UserRoundCog size={14} className="mr-2" aria-hidden />
            {t('account.switch')}
          </DropdownMenuItem>
          <DropdownMenuItem onClick={() => void leave({ switchAccount: false })}>
            <LogOut size={14} className="mr-2" aria-hidden />
            {t('account.signOut')}
          </DropdownMenuItem>
        </DropdownMenuContent>
      </DropdownMenu>
      {/* Opened from state once the menu has closed, never nested in it. */}
      <AlertDialog
        open={confirm !== null}
        onOpenChange={(open) => {
          if (!open) setConfirm(null)
        }}
      >
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>{t('account.unsent.title')}</AlertDialogTitle>
            <AlertDialogDescription>{t('account.unsent.description')}</AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel>{t('common:actions.cancel')}</AlertDialogCancel>
            <AlertDialogAction
              variant="destructive"
              onClick={() => {
                const how = confirm
                setConfirm(null)
                if (how) void signOut(how)
              }}
            >
              {confirm?.switchAccount ? t('account.unsent.switch') : t('account.unsent.signOut')}
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </div>
  )
}
