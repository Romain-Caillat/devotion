import { useRef, useState } from 'react'
import { toast } from 'sonner'
import { useTranslation } from 'react-i18next'
import type { TFunction } from 'i18next'
import { Button } from '@/components/ui/button'
import {
  previewImport,
  runImport,
  type ImportColumnType,
  type ImportOptions,
  type ImportPreview,
  type ImportProblem,
  type ImportReport,
  type ImportTreeNode,
} from '@/lib/api'
import { codeText } from '@/lib/errorMessages'
import { errorText } from '@/features/settings/errorText'

type Choice = ImportColumnType | 'skip'

/** The column types offered, in menu order. */
const CHOICES: Choice[] = ['text', 'number', 'date', 'boolean', 'select', 'multi-select', 'file', 'skip']

function typeLabel(type: Choice, t: TFunction<'import'>): string {
  switch (type) {
    case 'text':
      return t('types.text')
    case 'number':
      return t('types.number')
    case 'date':
      return t('types.date')
    case 'boolean':
      return t('types.boolean')
    case 'select':
      return t('types.select')
    case 'multi-select':
      return t('types.multiSelect')
    case 'file':
      return t('types.file')
    case 'skip':
      return t('types.skip')
  }
}

interface DatabaseChoices {
  titleColumn: number
  types: Choice[]
}

function sourceLabel(format: ImportPreview['format'], t: TFunction<'import'>): string {
  switch (format) {
    case 'notion':
      return t('sources.notion')
    case 'archive':
      return t('sources.archive')
    case 'markdown':
      return t('sources.markdown')
    case 'csv':
      return t('sources.csv')
  }
}

function choicesFrom(preview: ImportPreview): Record<string, DatabaseChoices> {
  const out: Record<string, DatabaseChoices> = {}
  for (const db of preview.databases) {
    out[db.key] = { titleColumn: db.titleColumn, types: db.columns.map((c) => c.type) }
  }
  return out
}

function optionsFrom(choices: Record<string, DatabaseChoices>): ImportOptions {
  const databases: ImportOptions['databases'] = {}
  for (const [key, c] of Object.entries(choices)) {
    databases[key] = {
      titleColumn: c.titleColumn,
      columns: c.types.map((type, index) => ({ index, type })),
    }
  }
  return { databases }
}

function Tree({ nodes }: { nodes: ImportTreeNode[] }) {
  const { t } = useTranslation(['import', 'common'])
  return (
    <ul className="ml-3 list-none space-y-0.5 border-l pl-2">
      {nodes.map((n, i) => (
        <li key={`${n.title}-${i}`}>
          <span className="text-sm">
            {n.kind === 'database' ? '▦ ' : ''}
            {n.title || t('common:untitled')}
            {n.kind === 'database' && (
              <span className="text-muted-foreground"> · {t('count.entries', { count: n.rows })}</span>
            )}
          </span>
          {n.children.length > 0 && <Tree nodes={n.children} />}
        </li>
      ))}
    </ul>
  )
}

function Problems({ problems, more = 0 }: { problems: ImportProblem[]; more?: number }) {
  const { t } = useTranslation('import')
  if (problems.length === 0) return null
  return (
    <details className="rounded border p-2 text-sm" open={problems.length <= 5}>
      <summary className="cursor-pointer font-medium">
        {t('problems.summary', { count: problems.length + more })}
      </summary>
      <ul className="mt-2 max-h-48 space-y-1 overflow-y-auto" data-testid="import-problems">
        {problems.map((p, i) => (
          <li key={i} className="break-words">
            <span className="text-muted-foreground">{p.path}</span> —{' '}
            {codeText(p.code, p.params, 'import') ?? t('problems.unknown')}
          </li>
        ))}
        {more > 0 && <li className="text-muted-foreground">{t('problems.more', { count: more })}</li>}
      </ul>
    </details>
  )
}

/**
 * platform/import-existing-data — brings existing content in: a Notion
 * export, a zip of Markdown / CSV files, a single page or table. Shows
 * what will be created (and lets the user fix each database column's
 * type) before anything is written, then reports what could not be
 * imported. Rendered inline in the Settings page (platform/gather-settings).
 */
export function ImportDataPanel() {
  const { t } = useTranslation(['import', 'common'])
  const [file, setFile] = useState<File | null>(null)
  const [preview, setPreview] = useState<ImportPreview | null>(null)
  const [choices, setChoices] = useState<Record<string, DatabaseChoices>>({})
  const [report, setReport] = useState<ImportReport | null>(null)
  const [busy, setBusy] = useState<'preview' | 'import' | null>(null)
  const inputRef = useRef<HTMLInputElement>(null)

  function reset() {
    setFile(null)
    setPreview(null)
    setChoices({})
    setReport(null)
    if (inputRef.current) inputRef.current.value = ''
  }

  async function pick(next: File | undefined) {
    if (!next) return
    reset()
    setFile(next)
    setBusy('preview')
    try {
      const p = await previewImport(next)
      setPreview(p)
      setChoices(choicesFrom(p))
    } catch (error) {
      toast.error(errorText(error, 'import', t('panel.cannotImport')))
      setFile(null)
    } finally {
      setBusy(null)
    }
  }

  async function confirm() {
    if (!file) return
    setBusy('import')
    try {
      const r = await runImport(file, optionsFrom(choices))
      setReport(r)
      const total = r.created.pages + r.created.databases + r.created.entries
      toast.success(total > 0 ? t('panel.finished') : t('panel.nothingNew'))
    } catch (error) {
      toast.error(errorText(error, 'import', t('panel.failed')))
    } finally {
      setBusy(null)
    }
  }

  function setType(key: string, index: number, type: Choice) {
    setChoices((prev) => {
      const db = prev[key]
      const types = db.types.slice()
      types[index] = type
      return { ...prev, [key]: { ...db, types } }
    })
  }

  function setTitleColumn(key: string, index: number) {
    setChoices((prev) => ({ ...prev, [key]: { ...prev[key], titleColumn: index } }))
  }

  return (
    <div className="space-y-4">
      <p className="text-sm text-muted-foreground">
        {t('panel.intro')}
      </p>

      {!report && (
        <label className="flex flex-col gap-1 text-sm">
          <span className="font-medium">{t('panel.fileLabel')}</span>
          <input
            ref={inputRef}
            type="file"
            accept=".zip,.md,.markdown,.txt,.csv"
            aria-label={t('panel.fileAriaLabel')}
            disabled={busy !== null}
            onChange={(e) => void pick(e.target.files?.[0])}
            className="text-sm"
          />
        </label>
      )}

      {busy === 'preview' && <p className="text-sm text-muted-foreground">{t('panel.reading')}</p>}

      {preview && !report && (
        <div className="space-y-4" data-testid="import-preview">
          <p className="text-sm">
            {t('preview.summary', {
              source: sourceLabel(preview.format, t),
              pages: t('count.pages', { count: preview.pages }),
              databases: t('count.databases', { count: preview.databases.length }),
              entries: t('count.entries', { count: preview.entries }),
              files: t('count.files', { count: preview.files }),
            })}
            {preview.alreadyImported > 0 &&
              ` ${t('preview.alreadyImported', { count: preview.alreadyImported })}`}
          </p>
          {preview.tree.length > 0 && (
            <div className="max-h-40 overflow-y-auto">
              <Tree nodes={preview.tree} />
              {preview.treeTruncated && (
                <p className="text-xs text-muted-foreground">{t('preview.andMore')}</p>
              )}
            </div>
          )}
          {preview.databases.map((db) => {
            const c = choices[db.key]
            if (!c) return null
            return (
              <fieldset key={db.key} className="space-y-2 rounded border p-3">
                <legend className="px-1 text-sm font-medium">
                  {db.title || t('common:untitled')} · {t('count.rows', { count: db.rows })}
                </legend>
                <label className="flex flex-wrap items-center gap-2 text-sm">
                  <span>{t('preview.titleColumn')}</span>
                  <select
                    aria-label={t('preview.titleColumnOf', { title: db.title })}
                    value={c.titleColumn}
                    onChange={(e) => setTitleColumn(db.key, Number(e.target.value))}
                    className="rounded border bg-background px-1 py-0.5"
                  >
                    {db.columns.map((col) => (
                      <option key={col.index} value={col.index}>
                        {col.name || t('preview.column', { number: col.index + 1 })}
                      </option>
                    ))}
                  </select>
                </label>
                <ul className="space-y-1">
                  {db.columns
                    .filter((col) => col.index !== c.titleColumn)
                    .map((col) => (
                      <li key={col.index} className="flex flex-wrap items-center gap-2 text-sm">
                        <span className="min-w-24 font-medium">
                          {col.name || t('preview.column', { number: col.index + 1 })}
                        </span>
                        <select
                          aria-label={t('preview.typeOf', {
                            name: col.name || t('preview.column', { number: col.index + 1 }),
                          })}
                          value={c.types[col.index]}
                          onChange={(e) => setType(db.key, col.index, e.target.value as Choice)}
                          className="rounded border bg-background px-1 py-0.5"
                        >
                          {CHOICES.map((choice) => (
                            <option key={choice} value={choice}>
                              {typeLabel(choice, t)}
                            </option>
                          ))}
                        </select>
                        {col.samples.length > 0 && (
                          <span className="min-w-0 truncate text-xs text-muted-foreground">
                            {t('preview.samples', { samples: col.samples.join(', ') })}
                          </span>
                        )}
                      </li>
                    ))}
                </ul>
              </fieldset>
            )
          })}
          <Problems problems={preview.problems} />
        </div>
      )}

      {report && (
        <div className="space-y-3" data-testid="import-report">
          <p className="text-sm">
            {t('report.summary', {
              pages: t('count.pages', { count: report.created.pages }),
              databases: t('count.databases', { count: report.created.databases }),
              entries: t('count.entries', { count: report.created.entries }),
              files: t('count.files', { count: report.created.files }),
            })}
            {report.alreadyImported > 0 &&
              ` ${t('report.alreadyImported', { count: report.alreadyImported })}`}
          </p>
          <Problems problems={report.problems} more={report.moreProblems} />
        </div>
      )}

      <div className="flex justify-end gap-2">
        {report ? (
          <Button variant="outline" onClick={reset}>
            {t('report.another')}
          </Button>
        ) : (
          <>
            {file && (
              <Button variant="outline" disabled={busy !== null} onClick={reset}>
                {t('common:actions.cancel')}
              </Button>
            )}
            <Button disabled={!preview || busy !== null} onClick={() => void confirm()}>
              {busy === 'import' ? t('panel.importing') : t('panel.import')}
            </Button>
          </>
        )}
      </div>
    </div>
  )
}
