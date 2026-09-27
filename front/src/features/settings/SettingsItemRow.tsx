import { useRef, useState, type ReactNode } from 'react'
import { useTranslation } from 'react-i18next'

import { Input } from '@/components/ui/input'
import { ItemMenu, ItemMenuItem } from '@/components/ui/item-menu'

interface SettingsItemRowProps {
  name: string
  /** Second line under the name (kind, dates, status). */
  detail: ReactNode
  /** Adds Rename to the menu. `onSave` gets a trimmed, changed name and
   *  resolves `true` once saved; on `false` the field stays open (the
   *  caller has shown why). */
  rename?: {
    label: string
    maxLength?: number
    onSave: (next: string) => Promise<boolean>
  }
  /** The row's main action, kept visible (Revoke, Remove). */
  primary: ReactNode
  /** Menu items shown after Rename. */
  menuItems?: ReactNode
  busy?: boolean
}

/**
 * `platform/unify-item-menus` — one row of a Settings list (devices,
 * passkeys). The main action stays a visible button; the others
 * (Rename, New link) live in the row's item menu: right-click, long
 * press, or Shift+F10 on the focused row. Rename swaps the name for a
 * field in place: Enter or blur saves, Escape cancels. While the field
 * is open the menu is off, so a right-click in it keeps the native
 * copy / paste menu.
 */
export function SettingsItemRow({
  name,
  detail,
  rename,
  primary,
  menuItems,
  busy = false,
}: SettingsItemRowProps) {
  const { t } = useTranslation('common')
  const [editing, setEditing] = useState(false)
  const [draft, setDraft] = useState(name)
  const [saving, setSaving] = useState(false)
  // Rename opens a field that saves on blur: the closing menu must not
  // pull focus back to the row, or the field would save untouched.
  const renameChosen = useRef(false)

  const cancel = () => {
    setEditing(false)
    setDraft(name)
  }

  const save = async () => {
    if (!rename) return
    const trimmed = draft.trim()
    if (!trimmed || trimmed === name) {
      cancel()
      return
    }
    setSaving(true)
    try {
      if (await rename.onSave(trimmed)) setEditing(false)
    } finally {
      setSaving(false)
    }
  }

  const disabled = busy || saving
  const hasMenu = Boolean(rename || menuItems)

  const row = (
    <li
      tabIndex={hasMenu && !editing ? 0 : undefined}
      className="flex items-center justify-between gap-2 rounded-md border border-border bg-card px-2 py-1.5 focus:outline-none focus-visible:ring-2 focus-visible:ring-ring"
    >
      <div className="flex min-w-0 flex-1 flex-col gap-0.5">
        {editing && rename ? (
          <Input
            autoFocus
            value={draft}
            aria-label={rename.label}
            maxLength={rename.maxLength}
            disabled={disabled}
            onChange={(e) => setDraft(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === 'Enter') void save()
              if (e.key === 'Escape') cancel()
            }}
            onBlur={() => void save()}
          />
        ) : (
          <span className="truncate font-medium">{name}</span>
        )}
        <span className="text-xs text-muted-foreground">{detail}</span>
      </div>
      <div className="flex shrink-0 items-center gap-1">{primary}</div>
    </li>
  )

  if (!hasMenu) return row

  return (
    <ItemMenu
      render={row}
      disabled={editing}
      finalFocus={() => {
        const back = !renameChosen.current
        renameChosen.current = false
        return back
      }}
    >
      {rename && (
        <ItemMenuItem
          disabled={disabled}
          onClick={() => {
            renameChosen.current = true
            setDraft(name)
            // The field sits inside the row, and an open menu takes back
            // focus that leaves it: open the field once the menu is gone.
            setTimeout(() => setEditing(true))
          }}
        >
          {t('actions.rename')}
        </ItemMenuItem>
      )}
      {menuItems}
    </ItemMenu>
  )
}
