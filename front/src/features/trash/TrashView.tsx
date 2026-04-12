import { useCallback, useEffect, useState } from 'react'
import { FileText, RotateCcw, Trash2 } from 'lucide-react'
import { toast } from 'sonner'
import { listTrashedPages, permanentDeleteBlock, restorePage } from '@/lib/api'
import type { Block } from '@/lib/types'

interface TrashViewProps {
  onRestored?: (page: Block) => void
  onPermanentlyDeleted?: (id: string) => void
}

export function TrashView({ onRestored, onPermanentlyDeleted }: TrashViewProps) {
  const [items, setItems] = useState<Block[]>([])
  const [loading, setLoading] = useState(true)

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
        toast.success('Page restored')
      } catch (e) {
        toast.error(e instanceof Error ? e.message : 'Restore failed', { duration: Infinity })
      }
    },
    [onRestored],
  )

  const handlePermanentDelete = useCallback(
    async (page: Block) => {
      const title = (page.properties.title as string) || 'Untitled'
      if (!window.confirm(`Permanently delete "${title}"? This cannot be undone.`)) return
      try {
        await permanentDeleteBlock(page.id)
        setItems((prev) => prev.filter((p) => p.id !== page.id))
        onPermanentlyDeleted?.(page.id)
        toast.success('Page permanently deleted')
      } catch (e) {
        toast.error(e instanceof Error ? e.message : 'Delete failed', { duration: Infinity })
      }
    },
    [onPermanentlyDeleted],
  )

  return (
    <div className="flex-1 overflow-y-auto px-4 py-8 md:px-12 md:py-12">
      <div className="mx-auto max-w-[720px]">
        <h1 className="text-3xl font-bold tracking-tight text-foreground">Trash</h1>
        <p className="mt-1 text-sm text-muted-foreground">
          Deleted pages. Restore or permanently delete them here.
        </p>

        <div className="mt-8">
          {loading && <p className="text-sm text-muted-foreground">Loading…</p>}
          {!loading && items.length === 0 && (
            <p className="text-sm text-muted-foreground">Trash is empty.</p>
          )}
          {!loading && items.length > 0 && (
            <ul className="divide-y divide-border rounded-md border border-border">
              {items.map((page) => {
                const title = (page.properties.title as string) || 'Untitled'
                const icon = (page.properties.icon as string) || null
                return (
                  <li
                    key={page.id}
                    className="flex items-center justify-between gap-4 px-4 py-3"
                  >
                    <div className="flex min-w-0 items-center gap-2">
                      {icon ? (
                        <span className="shrink-0 text-base leading-none" aria-hidden="true">
                          {icon}
                        </span>
                      ) : (
                        <FileText size={16} className="shrink-0 text-muted-foreground" />
                      )}
                      <span className="truncate text-sm">{title}</span>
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
                        onClick={() => handlePermanentDelete(page)}
                        className="flex items-center gap-1 rounded-md px-2 py-1 text-xs text-destructive hover:bg-destructive/10"
                        aria-label={`Delete ${title} permanently`}
                      >
                        <Trash2 size={12} />
                        Delete
                      </button>
                    </div>
                  </li>
                )
              })}
            </ul>
          )}
        </div>
      </div>
    </div>
  )
}
