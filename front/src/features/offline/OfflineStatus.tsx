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
import { createEntry, createPage, getPage, updateBlock } from '@/lib/api'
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
import { acknowledgeRejected } from '@/lib/saveQueue'
import { blockRoutePath, type Block } from '@/lib/types'
import { announcePageCreated } from './events'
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
            {groupKept(kept).map((versions) => (
              <KeptItem
                key={versions[0].id}
                versions={versions}
                name={name(versions[0].target, groupName(versions))}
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

const isCreated = (versions: KeptVersion[]) => versions.some((v) => v.origin === 'createEntry')

/**
 * One line per kept version, except an entry created on this device
 * and refused (its database gone, or out of reach): its title and
 * cells come back together, as one entry to re-create.
 */
export function groupKept(kept: KeptVersion[]): KeptVersion[][] {
  const created = new Set(kept.filter((v) => v.origin === 'createEntry').map((v) => v.target))
  const groups = new Map<string, KeptVersion[]>()
  const out: KeptVersion[][] = []
  for (const v of kept) {
    if (!created.has(v.target)) {
      out.push([v])
      continue
    }
    let group = groups.get(v.target)
    if (!group) {
      group = []
      groups.set(v.target, group)
      out.push(group)
    }
    group.push(v)
  }
  // The title first.
  for (const group of groups.values()) {
    group.sort((a, b) => (a.kind === 'title' ? -1 : b.kind === 'title' ? 1 : 0))
  }
  return out
}

function groupName(versions: KeptVersion[]): string {
  if (isCreated(versions)) {
    const title = versions.find((v) => v.kind === 'title')?.value
    if (typeof title === 'string' && title) return title
  }
  return versions[0].title
}

function KeptItem({
  versions,
  name,
  onOpen,
}: {
  versions: KeptVersion[]
  name: string
  onOpen: (path: string) => void
}) {
  const { t } = useTranslation(['sidebar', 'common'])
  const [busy, setBusy] = useState(false)
  const version = versions[0]
  const entry = isCreated(versions)
  const database = versions.find((v) => v.parent)?.parent

  const lineOf = (v: KeptVersion): string => {
    const text = keptText(v)
    const value = text === null ? t('offline.kept.protected') : text || t('offline.kept.emptyValue')
    if (v.kind === 'title') return text || t('common:untitled')
    return `${v.cell ?? ''} : ${value}`
  }
  // What Copy puts on the clipboard: null when a protected value is in
  // it (its clear text is never kept here).
  const text = entry
    ? versions.some((v) => keptText(v) === null)
      ? null
      : versions.map(lineOf).join('\n')
    : keptText(version)
  const shown = entry
    ? versions.map(lineOf).join('\n')
    : text === null
      ? t('offline.kept.protected')
      : text || t('offline.kept.emptyValue')
  const what = entry
    ? t('offline.kind.createEntry')
    : version.kind === 'cell'
      ? t('offline.kind.cell', { column: version.cell ?? '' })
      : version.kind === 'title'
        ? t('offline.kind.title')
        : t('offline.kind.body')
  const reason =
    version.code === 'NOT_FOUND'
      ? t('offline.kept.reason.notFound')
      : version.code === 'SUPERSEDED'
        ? t('offline.kept.reason.superseded')
        : version.code === 'CONFLICT'
          ? t('offline.kept.reason.conflict')
          : (codeText(version.code, version.params) ?? t('offline.kept.reason.other'))

  // Dealt with: it leaves the list, and the page stops saying "not saved".
  const done = () => {
    for (const v of versions) removeKept(v.id)
    acknowledgeRejected()
  }

  const copy = async () => {
    try {
      await navigator.clipboard.writeText(text ?? '')
      toast.success(t('offline.kept.copied'))
    } catch {
      toast.error(t('offline.kept.copyFailed'))
    }
  }

  // An entry created here comes back in its database, if that is still
  // there (else: copy it). A cell belongs to its entry: open it if it is
  // still there. A title or a body comes back as a new page.
  const recover = async () => {
    setBusy(true)
    try {
      if (entry) {
        if (!database) {
          toast.error(t('offline.kept.databaseGone'))
          return
        }
        const title = versions.find((v) => v.kind === 'title')
        const values: Record<string, unknown> = {}
        for (const v of versions) if (v.kind === 'cell' && v.cell) values[v.cell] = v.value
        let created: Block
        try {
          created = await createEntry(database, {
            ...(title ? { title: String(title.value ?? '') } : {}),
            ...(Object.keys(values).length > 0 ? { values } : {}),
          })
        } catch (err) {
          const status = (err as { status?: number } | null)?.status
          toast.error(status === 404 ? t('offline.kept.databaseGone') : t('offline.kept.recreateFailed'))
          return
        }
        done()
        announcePageCreated(created)
        toast.success(t('offline.kept.entryRecreated'))
        onOpen(blockRoutePath(created))
        return
      }
      if (version.kind === 'cell') {
        try {
          const found = await getPage(version.target)
          onOpen(blockRoutePath(found))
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
      const saved = await updateBlock(page.id, properties)
      done()
      // The sidebar lists it at once, under the name it now has.
      announcePageCreated({ ...page, ...(saved ?? {}), properties: { ...page.properties, ...(saved?.properties ?? {}), title } })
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
        {shown}
      </p>
      <div className="mt-2 flex flex-wrap gap-1">
        {text !== null && (
          <button type="button" onClick={() => void copy()} className={ACTION}>
            {t('offline.kept.copy')}
          </button>
        )}
        <button type="button" disabled={busy} onClick={() => void recover()} className={ACTION}>
          {entry
            ? t('offline.kept.recreateEntry')
            : version.kind === 'cell'
              ? t('offline.kept.openEntry')
              : t('offline.kept.recreate')}
        </button>
        <button type="button" onClick={done} className={`${ACTION} text-destructive`}>
          {t('offline.kept.abandon')}
        </button>
      </div>
    </li>
  )
}

const ACTION =
  'rounded-md bg-muted px-2 py-1 text-xs font-medium hover:bg-muted/70 disabled:opacity-60 pointer-coarse:min-h-11'
