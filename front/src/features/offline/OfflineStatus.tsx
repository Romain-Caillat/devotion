import { useEffect, useState } from 'react'
import { useNavigate } from 'react-router'
import { useTranslation } from 'react-i18next'
import { toast } from 'sonner'
import { ArchiveRestore, CloudUpload } from 'lucide-react'
import { Popover, PopoverContent, PopoverTrigger } from '@/components/ui/popover'
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog'
import { createPage, getPage, updateBlock } from '@/lib/api'
import { codeText } from '@/lib/errorMessages'
import { formatRelativeTime } from '@/lib/format'
import {
  keptText,
  nameOf,
  onKeptListRequested,
  pathOf,
  removeKept,
  type KeptVersion,
} from '@/lib/offline/kept'
import { blockRoutePath } from '@/lib/types'
import { useKeptVersions, useUnsentChanges } from './useOffline'

const ROW =
  'mt-1 flex w-full items-center gap-1.5 rounded-md px-2 py-1 text-left text-xs hover:bg-sidebar-accent/50 pointer-coarse:min-h-11'

/**
 * platform/work-offline, step 1 — in the sidebar footer, next to the
 * account: how many changes wait for the server (a click lists them:
 * what, where, since when), and the "À récupérer" list of kept
 * versions (changes the server refused for good), each with Copy,
 * Re-create and Abandon. Nothing shows while nothing waits.
 */
export function OfflineStatus({ onNavigate }: { onNavigate?: () => void }) {
  const { t } = useTranslation(['sidebar', 'common'])
  const navigate = useNavigate()
  const unsent = useUnsentChanges()
  const kept = useKeptVersions()
  const [keptOpen, setKeptOpen] = useState(false)

  useEffect(() => onKeptListRequested(() => setKeptOpen(true)), [])

  const go = (path: string) => {
    onNavigate?.()
    navigate(path)
  }
  const name = (id: string, known?: string) => known || nameOf(id) || t('common:untitled')

  return (
    <>
      {unsent.length > 0 && (
        <Popover>
          <PopoverTrigger className={`${ROW} text-amber-700 dark:text-amber-400`}>
            <CloudUpload size={14} aria-hidden />
            <span className="truncate">{t('offline.pending.button', { count: unsent.length })}</span>
          </PopoverTrigger>
          <PopoverContent sheet side="top" align="start" className="w-72 p-3" aria-label={t('offline.pending.title')}>
            <p className="text-sm font-medium">{t('offline.pending.title')}</p>
            <p className="mt-1 text-xs text-muted-foreground">{t('offline.pending.hint')}</p>
            <ul className="mt-2 flex max-h-64 flex-col gap-1 overflow-y-auto">
              {unsent.map((c) => (
                <li key={`${c.kind}:${c.target}:${c.cells?.join(',') ?? ''}:${c.at}`}>
                  <button
                    type="button"
                    onClick={() => go(pathOf(c.target))}
                    className="flex w-full flex-col rounded-md px-2 py-1 text-left text-xs hover:bg-muted pointer-coarse:min-h-11"
                  >
                    <span className="truncate font-medium">{name(c.target)}</span>
                    <span className="text-muted-foreground">
                      {t('offline.pending.line', {
                        what:
                          c.kind === 'setCells'
                            ? t('offline.kind.setCells', {
                                count: c.cells?.length ?? 0,
                                columns: c.cells?.join(', ') ?? '',
                              })
                            : t(`offline.kind.${c.kind}`),
                        when: formatRelativeTime(c.at),
                      })}
                    </span>
                  </button>
                </li>
              ))}
            </ul>
          </PopoverContent>
        </Popover>
      )}
      {kept.length > 0 && (
        <button type="button" onClick={() => setKeptOpen(true)} className={`${ROW} text-foreground`}>
          <ArchiveRestore size={14} aria-hidden />
          <span className="truncate">{t('offline.kept.button', { count: kept.length })}</span>
        </button>
      )}
      <Dialog open={keptOpen && kept.length > 0} onOpenChange={setKeptOpen}>
        <DialogContent className="sm:max-w-lg">
          <DialogHeader>
            <DialogTitle>{t('offline.kept.title')}</DialogTitle>
            <DialogDescription>{t('offline.kept.description')}</DialogDescription>
          </DialogHeader>
          <ul className="flex max-h-[60vh] flex-col gap-2 overflow-y-auto">
            {kept.map((v) => (
              <KeptItem
                key={v.id}
                version={v}
                name={name(v.target, v.title)}
                onOpen={(path) => {
                  setKeptOpen(false)
                  go(path)
                }}
              />
            ))}
          </ul>
        </DialogContent>
      </Dialog>
    </>
  )
}

function KeptItem({
  version,
  name,
  onOpen,
}: {
  version: KeptVersion
  name: string
  onOpen: (path: string) => void
}) {
  const { t } = useTranslation(['sidebar', 'common'])
  const [busy, setBusy] = useState(false)
  const text = keptText(version)
  const what =
    version.kind === 'cell'
      ? t('offline.kind.cell', { column: version.cell ?? '' })
      : version.kind === 'title'
        ? t('offline.kind.title')
        : t('offline.kind.body')
  const reason =
    version.code === 'NOT_FOUND'
      ? t('offline.kept.reason.notFound')
      : version.code === 'CONFLICT' || version.code === 'SUPERSEDED'
        ? t('offline.kept.reason.conflict')
        : (codeText(version.code, version.params) ?? t('offline.kept.reason.other'))

  const copy = async () => {
    try {
      await navigator.clipboard.writeText(text ?? '')
      toast.success(t('offline.kept.copied'))
    } catch {
      toast.error(t('offline.kept.copyFailed'))
    }
  }

  // A cell belongs to its entry: open it if it is still there. A title
  // or a body comes back as a new page holding what was typed.
  const recover = async () => {
    setBusy(true)
    try {
      if (version.kind === 'cell') {
        try {
          const entry = await getPage(version.target)
          onOpen(blockRoutePath(entry))
        } catch {
          toast.error(t('offline.kept.entryGone'))
        }
        return
      }
      const page = await createPage()
      const title =
        version.kind === 'title' ? String(version.value ?? '') : t('offline.kept.recoveredTitle', { name })
      const properties: Record<string, unknown> = { title }
      if (version.kind === 'body') properties.content = version.value
      await updateBlock(page.id, properties)
      removeKept(version.id)
      toast.success(t('offline.kept.recreated'))
      onOpen(blockRoutePath(page))
    } catch {
      toast.error(t('offline.kept.recreateFailed'))
    } finally {
      setBusy(false)
    }
  }

  return (
    <li className="rounded-lg border border-border p-2">
      <p className="truncate text-sm font-medium">{name}</p>
      <p className="text-xs text-muted-foreground">
        {t('offline.kept.line', { what, when: formatRelativeTime(version.at) })}
      </p>
      <p className="text-xs text-muted-foreground">{reason}</p>
      <p className="mt-1 line-clamp-3 rounded bg-muted px-2 py-1 text-xs whitespace-pre-wrap break-words">
        {text === null ? t('offline.kept.protected') : text || t('offline.kept.emptyValue')}
      </p>
      <div className="mt-2 flex flex-wrap gap-1">
        {text !== null && (
          <button type="button" onClick={() => void copy()} className={ACTION}>
            {t('offline.kept.copy')}
          </button>
        )}
        <button type="button" disabled={busy} onClick={() => void recover()} className={ACTION}>
          {version.kind === 'cell' ? t('offline.kept.openEntry') : t('offline.kept.recreate')}
        </button>
        <button
          type="button"
          onClick={() => removeKept(version.id)}
          className={`${ACTION} text-destructive`}
        >
          {t('offline.kept.abandon')}
        </button>
      </div>
    </li>
  )
}

const ACTION =
  'rounded-md bg-muted px-2 py-1 text-xs font-medium hover:bg-muted/70 disabled:opacity-60 pointer-coarse:min-h-11'
