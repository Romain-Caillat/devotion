import { useCallback, useEffect, useState } from 'react'
import { RotateCcw, Trash2 } from 'lucide-react'
import { toast } from 'sonner'
import { listTrashedPages, permanentDeleteBlock, restorePage } from '@/lib/api'
import type { Block } from '@/lib/types'
import { blockNoun, blockTitle, errorMessage } from '@/lib/utils'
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
  const [items, setItems] = useState<Block[]>([])
  const [loading, setLoading] = useState(true)
  const [pendingDelete, setPendingDelete] = useState<Block | null>(null)

  const refresh = useCallback(() => {
    setLoading(true)
    listTrashedPages()
      .then(setItems)
      .catch((e) => toast.error(e.message ?? 'Failed to load trash', { duration: Infinity }))
      .finally(() => setLoading(false))
  }, [])

  useEffect(() => {
    refresh()
  }, [refresh])

  const handleRestore = useCallback(
    async (page: Block) => {
      try {
        const restored = await restorePage(page.id)
        setItems((prev) => prev.filter((p) => p.id !== page.id))
        onRestored?.(restored)
        toast.success(`${blockNoun(page)} restored`)
      } catch (e) {
        toast.error(errorMessage(e, 'Restore failed'), { duration: Infinity })
      }
    },
    [onRestored],
  )

  const confirmDelete = useCallback(async () => {
    const page = pendingDelete
    if (!page) return
    setPendingDelete(null)
    try {
      await permanentDeleteBlock(page.id)
      setItems((prev) => prev.filter((p) => p.id !== page.id))
      toast.success(`${blockNoun(page)} permanently deleted`)
    } catch (e) {
      toast.error(errorMessage(e, 'Delete failed'), { duration: Infinity })
    }
  }, [pendingDelete])

  return (
    <div className="flex-1 overflow-y-auto px-4 py-8 max-md:pb-24 md:px-24 md:py-12">
      <div className="w-full">
        <h1 className="text-3xl font-bold tracking-tight text-foreground">Trash</h1>
        <p className="mt-1 text-sm text-muted-foreground">
          Deleted pages and databases. Restoring one brings back everything
          that went to the trash with it.
        </p>

        <div className="mt-8">
          {loading && <p className="text-sm text-muted-foreground">Loading…</p>}
          {!loading && items.length === 0 && (
            <p className="text-sm text-muted-foreground">Trash is empty.</p>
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
                              {formatDeletedAt(page.updatedAt)}
                            </span>
                          </div>
                        </div>
                        <div className="flex shrink-0 items-center gap-1">
                          <button
                            type="button"
                            onClick={() => handleRestore(page)}
                            className="flex items-center gap-1 rounded-md px-2 py-1 text-xs text-muted-foreground hover:bg-muted hover:text-foreground"
                            aria-label={`Restore ${title}`}
                          >
                            <RotateCcw size={12} />
                            Restore
                          </button>
                          <button
                            type="button"
                            onClick={() => setPendingDelete(page)}
                            className="flex items-center gap-1 rounded-md px-2 py-1 text-xs text-destructive hover:bg-destructive/10"
                            aria-label={`Delete ${title} permanently`}
                          >
                            <Trash2 size={12} />
                            Delete
                          </button>
                        </div>
                      </li>
                    }
                  >
                    <ItemMenuItem onClick={() => handleRestore(page)}>
                      <RotateCcw size={14} aria-hidden />
                      Restore
                    </ItemMenuItem>
                    <ItemMenuSeparator />
                    <ItemMenuItem variant="destructive" onClick={() => setPendingDelete(page)}>
                      <Trash2 size={14} aria-hidden />
                      Delete permanently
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
                ? `Permanently delete ${blockNoun(pendingDelete).toLowerCase()}?`
                : 'Permanently delete?'}
            </AlertDialogTitle>
            {/* The hard delete takes the trashed subtree with it — a page's
                nested databases and their entries — so the dialog has to say
                so instead of naming only the row that was clicked. */}
            <AlertDialogDescription>
              {pendingDelete
                ? `"${blockTitle(pendingDelete)}" and everything inside it will be permanently deleted. This cannot be undone.`
                : ''}
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel>Cancel</AlertDialogCancel>
            <AlertDialogAction onClick={confirmDelete}>Delete</AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </div>
  )
}

const RELATIVE_FORMAT = new Intl.RelativeTimeFormat(undefined, { numeric: 'auto' })

/**
 * Render a "deleted X ago" hint based on the block's `updatedAt`. We
 * don't have a dedicated `deletedAt` column — the soft-delete flips
 * `alive=false` and bumps `updatedAt` in the same write, so the
 * timestamp is accurate enough to disambiguate two homonym entries
 * (audit 2026-04-25 MEDIUM-2).
 */
function formatDeletedAt(iso: string): string {
  const ts = Date.parse(iso)
  if (Number.isNaN(ts)) return ''
  const diffMs = ts - Date.now()
  const absSec = Math.abs(diffMs / 1000)
  let value: number
  let unit: Intl.RelativeTimeFormatUnit
  if (absSec < 60) {
    value = Math.round(diffMs / 1000)
    unit = 'second'
  } else if (absSec < 3600) {
    value = Math.round(diffMs / 60000)
    unit = 'minute'
  } else if (absSec < 86400) {
    value = Math.round(diffMs / 3600000)
    unit = 'hour'
  } else if (absSec < 86400 * 30) {
    value = Math.round(diffMs / 86400000)
    unit = 'day'
  } else if (absSec < 86400 * 365) {
    value = Math.round(diffMs / (86400000 * 30))
    unit = 'month'
  } else {
    value = Math.round(diffMs / (86400000 * 365))
    unit = 'year'
  }
  return `Deleted ${RELATIVE_FORMAT.format(value, unit)}`
}
