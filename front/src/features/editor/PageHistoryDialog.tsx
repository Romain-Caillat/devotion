import { useEffect, useState } from 'react'
import { useTranslation } from 'react-i18next'
import { i18n } from '@/i18n'
import { formatDateTime, formatTime } from '@/lib/format'
import { apiErrorMessage } from '@/lib/errorMessages'
import { History } from 'lucide-react'
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog'
import { Button } from '@/components/ui/button'
import {
  getPageRevision,
  listPageHistory,
  type PageRevision,
  type PageRevisionSummary,
} from '@/lib/api'
import { cn } from '@/lib/utils'
import { contentLines, diffLines, valueChanges } from './pageHistory'

interface PageHistoryDialogProps {
  open: boolean
  onOpenChange: (open: boolean) => void
  pageId: string
  /** Editors can bring a version back; viewers can only look. */
  canRestore: boolean
  onRestore: (revision: PageRevision) => Promise<void>
}

function startOfDay(d: Date): number {
  return new Date(d.getFullYear(), d.getMonth(), d.getDate()).getTime()
}

/** "Today, 14:32", "Yesterday, 09:10", else the full date. */
export function formatWhen(iso: string, now: Date = new Date()): string {
  const d = new Date(iso)
  const time = formatTime(d)
  const days = Math.round((startOfDay(now) - startOfDay(d)) / 86_400_000)
  if (days === 0) return i18n.t('editor:history.today', { time })
  if (days === 1) return i18n.t('editor:history.yesterday', { time })
  return formatDateTime(d)
}

function authorLabel(r: PageRevisionSummary): string {
  if (r.authors.length === 0) return i18n.t('editor:history.earlierVersion')
  return r.authors.map((a) => a.email ?? i18n.t('editor:history.someone')).join(', ')
}

/**
 * editor/restore-page-history — the page's versions, newest first. The
 * selected one shows what changed compared with the version before it:
 * struck-through lines were removed, highlighted lines were added.
 */
export function PageHistoryDialog({
  open,
  onOpenChange,
  pageId,
  canRestore,
  onRestore,
}: PageHistoryDialogProps) {
  const [versions, setVersions] = useState<PageRevisionSummary[] | null>(null)
  const [selectedId, setSelectedId] = useState<string | null>(null)
  const [selected, setSelected] = useState<PageRevision | null>(null)
  const [error, setError] = useState<string | null>(null)
  const [restoring, setRestoring] = useState(false)
  const { t } = useTranslation(['editor', 'common'])

  useEffect(() => {
    if (!open) return
    let cancelled = false
    setVersions(null)
    setSelected(null)
    setSelectedId(null)
    setError(null)
    listPageHistory(pageId)
      .then((list) => {
        if (cancelled) return
        setVersions(list)
        setSelectedId(list[0]?.id ?? null)
      })
      .catch((e) => !cancelled && setError(apiErrorMessage(e, 'editor') ?? t('history.loadFailed')))
    return () => {
      cancelled = true
    }
  }, [open, pageId, t])

  useEffect(() => {
    if (!selectedId) return
    let cancelled = false
    setSelected(null)
    getPageRevision(pageId, selectedId)
      .then((r) => !cancelled && setSelected(r))
      .catch((e) => !cancelled && setError(apiErrorMessage(e, 'editor') ?? t('history.versionLoadFailed')))
    return () => {
      cancelled = true
    }
  }, [pageId, selectedId, t])

  const isCurrent = selected !== null && versions?.[0]?.id === selected.id
  const before = selected?.previousProperties ?? null
  const after = selected?.properties
  const lines = after
    ? before
      ? diffLines(contentLines(before.content), contentLines(after.content))
      : contentLines(after.content).map((text) => ({ kind: 'same' as const, text }))
    : []
  const titleChanged = before !== null && after !== undefined && (before.title ?? '') !== (after.title ?? '')
  const values = after && before ? valueChanges(before.values, after.values) : []

  const handleRestore = async () => {
    if (!selected) return
    setRestoring(true)
    try {
      await onRestore(selected)
      onOpenChange(false)
    } finally {
      setRestoring(false)
    }
  }

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent className="sm:max-w-3xl" data-testid="page-history-dialog">
        <DialogHeader>
          <DialogTitle>{t('history.title')}</DialogTitle>
          <DialogDescription>
            {t('history.intro')}
          </DialogDescription>
        </DialogHeader>
        {error && <p className="text-destructive">{error}</p>}
        {versions && versions.length === 0 && (
          <p className="py-8 text-center text-muted-foreground">
            {t('history.empty')}
          </p>
        )}
        {versions && versions.length > 0 && (
          <div className="flex max-h-[65vh] flex-col gap-3 md:flex-row">
            <ul className="flex shrink-0 flex-col gap-0.5 overflow-y-auto md:w-56" aria-label={t('history.versionsAriaLabel')}>
              {versions.map((v, i) => (
                <li key={v.id}>
                  <button
                    type="button"
                    onClick={() => setSelectedId(v.id)}
                    aria-current={v.id === selectedId}
                    className={cn(
                      'w-full rounded-md px-2 py-1.5 text-left hover:bg-muted',
                      v.id === selectedId && 'bg-muted',
                    )}
                  >
                    <span className="block font-medium">{formatWhen(v.updatedAt)}</span>
                    <span className="block truncate text-xs text-muted-foreground">
                      {i === 0
                        ? t('history.current', { authors: authorLabel(v) })
                        : authorLabel(v)}
                    </span>
                  </button>
                </li>
              ))}
            </ul>
            <div className="min-w-0 flex-1 overflow-y-auto rounded-md border p-3">
              {!selected ? (
                <p className="text-muted-foreground">{t('common:status.loading')}</p>
              ) : (
                <div className="flex flex-col gap-2" data-testid="page-history-preview">
                  <h3 className="text-lg font-semibold">
                    {titleChanged && (
                      <span className="mr-2 text-muted-foreground line-through">
                        {before?.title || t('common:untitled')}
                      </span>
                    )}
                    {after?.title || t('common:untitled')}
                  </h3>
                  {values.length > 0 && (
                    <ul className="text-xs">
                      {values.map((c) => (
                        <li key={c.name}>
                          <span className="font-medium">{t('history.valueName', { name: c.name })}</span>{' '}
                          <span className="text-muted-foreground line-through">{c.before}</span>
                          {' → '}
                          <span>{c.after}</span>
                        </li>
                      ))}
                    </ul>
                  )}
                  {lines.length === 0 && <p className="text-muted-foreground">{t('history.emptyPage')}</p>}
                  {lines.map((line, i) => (
                    <p
                      key={i}
                      data-diff={line.kind}
                      className={cn(
                        'whitespace-pre-wrap rounded px-1',
                        line.kind === 'added' && 'bg-emerald-500/15',
                        line.kind === 'removed' && 'bg-red-500/10 text-muted-foreground line-through',
                      )}
                    >
                      {line.text}
                    </p>
                  ))}
                </div>
              )}
            </div>
          </div>
        )}
        {canRestore && versions && versions.length > 0 && (
          <div className="flex justify-end">
            <Button onClick={handleRestore} disabled={!selected || isCurrent || restoring}>
              <History />
              {isCurrent ? t('history.isCurrent') : t('history.restore')}
            </Button>
          </div>
        )}
      </DialogContent>
    </Dialog>
  )
}
