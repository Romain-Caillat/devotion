import { useState, type ReactElement, type ReactNode } from 'react'
import { Copy, ExternalLink, Trash2 } from 'lucide-react'
import { useTranslation } from 'react-i18next'

import type { Block } from '@/lib/types'
import { blockTitle } from '@/lib/utils'
import {
  ItemMenu,
  ItemMenuItem,
  ItemMenuSeparator,
  type ItemMenuProps,
} from '@/components/ui/item-menu'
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

export interface EntryMenuProps {
  entry: Block
  /** The row, card, event or bar the menu belongs to. */
  render: ReactElement
  onOpen?: (entry: Block) => void
  onDuplicate?: (entry: Block) => void
  /** Runs once the user confirmed. */
  onDelete?: (entry: Block) => void
  /** Extra items of the surface (e.g. "Remove date"), shown after the
   *  shared ones and before Delete. */
  children?: ReactNode
  disabled?: boolean
  onOpenChange?: (open: boolean) => void
  /** See ItemMenu: `false` when an extra item opens a dialog. */
  finalFocus?: ItemMenuProps['finalFocus']
}

/**
 * `platform/unify-item-menus` — the one menu of a database entry, the
 * same on table rows, cards, calendar events, timeline bars and the
 * agenda: Open, Duplicate, Delete (after a confirm). Opens like every
 * item menu (see components/ui/item-menu.tsx). An item whose callback
 * is missing is not shown.
 *
 * The API calls stay with the caller: `duplicatePage` duplicates an
 * entry too (entries are page blocks), appends "(Copy)" to the title
 * and refuses an entry holding a nested database, so the caller shows
 * that error. `deleteBlock` moves the entry to the trash.
 */
export function EntryMenu({
  entry,
  render,
  onOpen,
  onDuplicate,
  onDelete,
  children,
  disabled,
  onOpenChange,
  finalFocus,
}: EntryMenuProps) {
  // The confirm lives beside the menu, not in it: the menu unmounts as
  // soon as an item is chosen.
  const { t } = useTranslation(['database', 'common'])
  const [confirming, setConfirming] = useState(false)
  const title = blockTitle(entry, t('common:untitled'))
  const shared = onOpen || onDuplicate

  return (
    <>
      <ItemMenu
        render={render}
        disabled={disabled}
        onOpenChange={onOpenChange}
        finalFocus={finalFocus}
      >
        {onOpen && (
          <ItemMenuItem onClick={() => onOpen(entry)}>
            <ExternalLink aria-hidden />
            {t('common:actions.open')}
          </ItemMenuItem>
        )}
        {onDuplicate && (
          <ItemMenuItem onClick={() => onDuplicate(entry)}>
            <Copy aria-hidden />
            {t('common:actions.duplicate')}
          </ItemMenuItem>
        )}
        {children}
        {onDelete && (
          <>
            {(shared || children) && <ItemMenuSeparator />}
            <ItemMenuItem variant="destructive" onClick={() => setConfirming(true)}>
              <Trash2 aria-hidden />
              {t('common:actions.delete')}
            </ItemMenuItem>
          </>
        )}
      </ItemMenu>
      {onDelete && (
        <AlertDialog open={confirming} onOpenChange={setConfirming}>
          <AlertDialogContent>
            <AlertDialogHeader>
              <AlertDialogTitle>{t('entryMenu.deleteTitle')}</AlertDialogTitle>
              <AlertDialogDescription>
                {t('entryMenu.deleteDescription', { title })}
              </AlertDialogDescription>
            </AlertDialogHeader>
            <AlertDialogFooter>
              <AlertDialogCancel>{t('common:actions.cancel')}</AlertDialogCancel>
              <AlertDialogAction
                variant="destructive"
                onClick={() => {
                  setConfirming(false)
                  onDelete(entry)
                }}
              >
                {t('common:actions.delete')}
              </AlertDialogAction>
            </AlertDialogFooter>
          </AlertDialogContent>
        </AlertDialog>
      )}
    </>
  )
}
