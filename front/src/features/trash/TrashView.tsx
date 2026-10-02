import { useCallback, useEffect, useState } from 'react'
import { RotateCcw, Trash2 } from 'lucide-react'
import { toast } from 'sonner'
import { useTranslation } from 'react-i18next'
import { useDocumentTitle } from '@/lib/documentTitle'
import { listTrashedPages, permanentDeleteBlock, restorePage } from '@/lib/api'
import type { Block } from '@/lib/types'
import { blockKind, blockTitle } from '@/lib/utils'
import { apiErrorText } from '@/lib/errorMessages'
import { formatRelativeTime } from '@/lib/format'
import { i18n } from '@/i18n'
import { BlockIcon } from '@/components/BlockIcon'
import { ItemMenu, ItemMenuItem, ItemMenuSeparator } from '@/components/ui/item-menu'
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

interface TrashViewProps {
  onRestored?: (page: Block) => void
}

export function TrashView({ onRestored }: TrashViewProps) {
  const { t } = useTranslation(['trash', 'common'])
  useDocumentTitle(t('view.title'))
  const [items, setItems] = useState<Block[]>([])
  const [loading, setLoading] = useState(true)
  const [pendingDelete, setPendingDelete] = useState<Block | null>(null)

  const refresh = useCallback(() => {
    setLoading(true)
    listTrashedPages()
      .then(setItems)
      .catch((e) => toast.error(apiErrorText(e, t('view.loadFailed'), 'trash'), { duration: Infinity }))
      .finally(() => setLoading(false))
  }, [t])

  useEffect(() => {
    refresh()
  }, [refresh])

  const handleRestore = useCallback(
    async (page: Block) => {
      try {
        const restored = await restorePage(page.id)
        setItems((prev) => prev.filter((p) => p.id !== page.id))
        onRestored?.(restored)
        toast.success(t(`restored.${blockKind(page)}`))
      } catch (e) {
        toast.error(apiErrorText(e, t('restoreFailed'), 'trash'), { duration: Infinity })
      }
    },
    [onRestored, t],
  )

  const confirmDelete = useCallback(async () => {
    const page = pendingDelete
    if (!page) return
    setPendingDelete(null)
    try {
      await permanentDeleteBlock(page.id)
      setItems((prev) => prev.filter((p) => p.id !== page.id))
      toast.success(t(`deleted.${blockKind(page)}`))
    } catch (e) {
      toast.error(apiErrorText(e, t('deleteFailed'), 'trash'), { duration: Infinity })
    }
  }, [pendingDelete, t])

  return (
    <div className="flex-1 overflow-y-auto px-4 py-8 max-md:pb-24 md:px-24 md:py-12">
      <div className="w-full">
        <h1 className="text-3xl font-bold tracking-tight text-foreground">{t('view.title')}</h1>
        <p className="mt-1 text-sm text-muted-foreground">
          {t('view.intro')}
        </p>

        <div className="mt-8">
          {loading && <p className="text-sm text-muted-foreground">{t('common:status.loading')}</p>}
          {!loading && items.length === 0 && (
            <p className="text-sm text-muted-foreground">{t('view.empty')}</p>
          )}
          {!loading && items.length > 0 && (
            <ul className="divide-y divide-border rounded-md border border-border">
              {items.map((page) => {
                const title = blockTitle(page)
                // `platform/unify-item-menus` — the row also opens its
                // menu (right-click, long press, Shift+F10). The inline
                // buttons stay: in a trash list they are the main action.
                return (
                  <ItemMenu
                    key={page.id}
                    render={
                      <li
                        tabIndex={0}
                        className="flex items-center justify-between gap-4 px-4 py-3 focus:outline-none focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-ring"
                      >
                        <div className="flex min-w-0 items-center gap-2">
                          <BlockIcon block={page} size={16} />
                          <div className="flex min-w-0 flex-col">
                            <span className="truncate text-sm">{title}</span>
                            <span className="truncate text-xs text-muted-foreground">
                              {deletedAtLabel(page)}
                            </span>
                          </div>
                        </div>
                        <div className="flex shrink-0 items-center gap-1">
                          <button
                            type="button"
                            onClick={() => handleRestore(page)}
                            className="flex items-center gap-1 rounded-md px-2 py-1 text-xs text-muted-foreground hover:bg-muted hover:text-foreground"
                            aria-label={t('row.restoreAriaLabel', { title })}
                          >
                            <RotateCcw size={12} />
                            {t('common:actions.restore')}
                          </button>
                          <button
                            type="button"
                            onClick={() => setPendingDelete(page)}
                            className="flex items-center gap-1 rounded-md px-2 py-1 text-xs text-destructive hover:bg-destructive/10"
                            aria-label={t('row.deleteAriaLabel', { title })}
                          >
                            <Trash2 size={12} />
                            {t('common:actions.delete')}
                          </button>
                        </div>
                      </li>
                    }
                  >
                    <ItemMenuItem onClick={() => handleRestore(page)}>
                      <RotateCcw size={14} aria-hidden />
                      {t('common:actions.restore')}
                    </ItemMenuItem>
                    <ItemMenuSeparator />
                    <ItemMenuItem variant="destructive" onClick={() => setPendingDelete(page)}>
                      <Trash2 size={14} aria-hidden />
                      {t('row.deletePermanently')}
                    </ItemMenuItem>
                  </ItemMenu>
                )
              })}
            </ul>
          )}
        </div>
      </div>

      <AlertDialog
        open={pendingDelete !== null}
        onOpenChange={(open) => !open && setPendingDelete(null)}
      >
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>
              {pendingDelete
                ? t(`confirm.title.${blockKind(pendingDelete)}`)
                : t('confirm.titleFallback')}
            </AlertDialogTitle>
            {/* The hard delete takes the trashed subtree with it — a page's
                nested databases and their entries — so the dialog has to say
                so instead of naming only the row that was clicked. */}
            <AlertDialogDescription>
              {pendingDelete
                ? t('confirm.description', { title: blockTitle(pendingDelete) })
                : ''}
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel>{t('common:actions.cancel')}</AlertDialogCancel>
            <AlertDialogAction onClick={confirmDelete}>{t('common:actions.delete')}</AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </div>
  )
}

/**
 * Render a "deleted X ago" hint based on the block's `updatedAt`. We
 * don't have a dedicated `deletedAt` column — the soft-delete flips
 * `alive=false` and bumps `updatedAt` in the same write, so the
 * timestamp is accurate enough to disambiguate two homonym entries
 * (audit 2026-04-25 MEDIUM-2). One sentence per kind: French agrees
 * "Supprimée" / "Supprimé" with the noun.
 */
function deletedAtLabel(page: Block): string {
  const ts = Date.parse(page.updatedAt)
  if (Number.isNaN(ts)) return ''
  return i18n.t(`trash:row.deletedAt.${blockKind(page)}`, { when: formatRelativeTime(ts) })
}
