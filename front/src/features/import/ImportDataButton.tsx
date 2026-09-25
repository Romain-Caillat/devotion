import { useRef, useState } from 'react'
import { Upload } from 'lucide-react'
import { toast } from 'sonner'
import { Button } from '@/components/ui/button'
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog'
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
import { errorMessage } from '@/lib/utils'

const TYPE_LABELS: Record<ImportColumnType | 'skip', string> = {
  text: 'Text',
  number: 'Number',
  date: 'Date',
  boolean: 'Checkbox',
  select: 'Select',
  'multi-select': 'Multi-select',
  file: 'File',
  skip: "Don't import",
}

type Choice = ImportColumnType | 'skip'

interface DatabaseChoices {
  titleColumn: number
  types: Choice[]
}

const SOURCE_LABELS: Record<ImportPreview['format'], string> = {
  notion: 'Notion export',
  archive: 'Archive of notes',
  markdown: 'Markdown page',
  csv: 'CSV table',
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

function plural(n: number, one: string, many = `${one}s`): string {
  return `${n} ${n === 1 ? one : many}`
}

function Tree({ nodes }: { nodes: ImportTreeNode[] }) {
  return (
    <ul className="ml-3 list-none space-y-0.5 border-l pl-2">
      {nodes.map((n, i) => (
        <li key={`${n.title}-${i}`}>
          <span className="text-sm">
            {n.kind === 'database' ? '▦ ' : ''}
            {n.title}
            {n.kind === 'database' && (
              <span className="text-muted-foreground"> · {plural(n.rows, 'entry', 'entries')}</span>
            )}
          </span>
          {n.children.length > 0 && <Tree nodes={n.children} />}
        </li>
      ))}
    </ul>
  )
}

function Problems({ problems, more = 0 }: { problems: ImportProblem[]; more?: number }) {
  if (problems.length === 0) return null
  return (
    <details className="rounded border p-2 text-sm" open={problems.length <= 5}>
      <summary className="cursor-pointer font-medium">
        {plural(problems.length + more, 'item')} could not be imported as is
      </summary>
      <ul className="mt-2 max-h-48 space-y-1 overflow-y-auto" data-testid="import-problems">
        {problems.map((p, i) => (
          <li key={i} className="break-words">
            <span className="text-muted-foreground">{p.path}</span> — {p.message}
          </li>
        ))}
        {more > 0 && <li className="text-muted-foreground">…and {more} more</li>}
      </ul>
    </details>
  )
}

/**
 * platform/import-existing-data — sidebar entry that brings existing
 * content in: a Notion export, a zip of Markdown / CSV files, a single
 * page or table. Shows what will be created (and lets the user fix
 * each database column's type) before anything is written, then
 * reports what could not be imported.
 */
export function ImportDataButton() {
  const [open, setOpen] = useState(false)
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
      toast.error(errorMessage(error, 'This file cannot be imported'))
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
      toast.success(total > 0 ? 'Import finished.' : 'Nothing new to import.')
    } catch (error) {
      toast.error(errorMessage(error, 'Import failed'))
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
    <>
      <button
        type="button"
        onClick={() => setOpen(true)}
        className="flex w-full items-center gap-1.5 rounded px-2 py-1 text-left text-xs text-muted-foreground hover:bg-accent hover:text-foreground"
      >
        <Upload size={14} aria-hidden />
        <span className="truncate">Import data</span>
      </button>
      <Dialog
        open={open}
        onOpenChange={(next) => {
          if (busy) return
          setOpen(next)
          if (!next) reset()
        }}
      >
        <DialogContent className="max-h-[90dvh] overflow-y-auto sm:max-w-2xl">
          <DialogHeader>
            <DialogTitle>Import data</DialogTitle>
            <DialogDescription>
              Bring in a Notion export (Markdown &amp; CSV, as a .zip), a zip of Markdown notes, a
              single .md page or a .csv table. You will see what is going to be created before
              anything is imported. Importing the same file again adds only what is new.
            </DialogDescription>
          </DialogHeader>

          {!report && (
            <label className="flex flex-col gap-1 text-sm">
              <span className="font-medium">File</span>
              <input
                ref={inputRef}
                type="file"
                accept=".zip,.md,.markdown,.txt,.csv"
                aria-label="File to import"
                disabled={busy !== null}
                onChange={(e) => void pick(e.target.files?.[0])}
                className="text-sm"
              />
            </label>
          )}

          {busy === 'preview' && <p className="text-sm text-muted-foreground">Reading the file…</p>}

          {preview && !report && (
            <div className="space-y-4" data-testid="import-preview">
              <p className="text-sm">
                {SOURCE_LABELS[preview.format]}: {plural(preview.pages, 'page')},{' '}
                {plural(preview.databases.length, 'database')},{' '}
                {plural(preview.entries, 'entry', 'entries')}, {plural(preview.files, 'file')}.
                {preview.alreadyImported > 0 &&
                  ` ${plural(preview.alreadyImported, 'item')} already imported will be left as they are.`}
              </p>
              {preview.tree.length > 0 && (
                <div className="max-h-40 overflow-y-auto">
                  <Tree nodes={preview.tree} />
                  {preview.treeTruncated && (
                    <p className="text-xs text-muted-foreground">…and more</p>
                  )}
                </div>
              )}
              {preview.databases.map((db) => {
                const c = choices[db.key]
                if (!c) return null
                return (
                  <fieldset key={db.key} className="space-y-2 rounded border p-3">
                    <legend className="px-1 text-sm font-medium">
                      {db.title} · {plural(db.rows, 'row')}
                    </legend>
                    <label className="flex flex-wrap items-center gap-2 text-sm">
                      <span>Title column</span>
                      <select
                        aria-label={`Title column of ${db.title}`}
                        value={c.titleColumn}
                        onChange={(e) => setTitleColumn(db.key, Number(e.target.value))}
                        className="rounded border bg-background px-1 py-0.5"
                      >
                        {db.columns.map((col) => (
                          <option key={col.index} value={col.index}>
                            {col.name || `Column ${col.index + 1}`}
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
                              {col.name || `Column ${col.index + 1}`}
                            </span>
                            <select
                              aria-label={`Type of ${col.name || `column ${col.index + 1}`}`}
                              value={c.types[col.index]}
                              onChange={(e) => setType(db.key, col.index, e.target.value as Choice)}
                              className="rounded border bg-background px-1 py-0.5"
                            >
                              {(Object.keys(TYPE_LABELS) as Choice[]).map((t) => (
                                <option key={t} value={t}>
                                  {TYPE_LABELS[t]}
                                </option>
                              ))}
                            </select>
                            {col.samples.length > 0 && (
                              <span className="min-w-0 truncate text-xs text-muted-foreground">
                                e.g. {col.samples.join(', ')}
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
                Created {plural(report.created.pages, 'page')},{' '}
                {plural(report.created.databases, 'database')},{' '}
                {plural(report.created.entries, 'entry', 'entries')} and{' '}
                {plural(report.created.files, 'file')}.
                {report.alreadyImported > 0 &&
                  ` ${plural(report.alreadyImported, 'item')} had already been imported and were left as they are.`}
              </p>
              <Problems problems={report.problems} more={report.moreProblems} />
            </div>
          )}

          <DialogFooter>
            {report ? (
              <Button onClick={() => (setOpen(false), reset())}>Done</Button>
            ) : (
              <>
                <Button variant="outline" disabled={busy !== null} onClick={() => (setOpen(false), reset())}>
                  Cancel
                </Button>
                <Button disabled={!preview || busy !== null} onClick={() => void confirm()}>
                  {busy === 'import' ? 'Importing…' : 'Import'}
                </Button>
              </>
            )}
          </DialogFooter>
        </DialogContent>
      </Dialog>
    </>
  )
}
