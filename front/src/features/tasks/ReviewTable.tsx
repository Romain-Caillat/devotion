import { useId, useState } from 'react'
import { useTranslation } from 'react-i18next'
import { X } from 'lucide-react'
import { Button } from '@/components/ui/button'
import type { ReviewColumn, ReviewFlag, ReviewRow, ReviewedRow } from '@/lib/assistant'
import { formatNumber } from '@/lib/format'

/** A cell as the person edits it. */
type Draft = string | boolean

interface DraftRow {
  key: number
  title: string
  cells: Record<string, Draft>
  flags: Record<string, ReviewFlag>
  written: Record<string, string>
}

let nextKey = 0

function draftOf(column: ReviewColumn, value: unknown): Draft {
  if (column.type === 'boolean') return value === true
  if (value === undefined || value === null) return ''
  if (column.type === 'date' && typeof value === 'string') return value.slice(0, 10)
  if (Array.isArray(value)) return value.join(', ')
  // "1,2" in French: the server reads either separator.
  if (typeof value === 'number') return formatNumber(value, { useGrouping: false, maximumFractionDigits: 20 })
  return String(value)
}

function valueOf(column: ReviewColumn, draft: Draft): unknown {
  // An unticked box is an empty cell, like any cell left blank.
  if (column.type === 'boolean') return draft === true ? true : null
  const text = String(draft).trim()
  if (!text) return null
  if (column.type === 'multi-select') {
    return text
      .split(',')
      .map((s) => s.trim())
      .filter(Boolean)
  }
  return text
}

/**
 * intelligence/work-in-my-space — a batch of entries, checked before it
 * is created. Each row read by the assistant, its doubtful cells and
 * ambiguous dates highlighted with what was read; the person corrects,
 * removes rows, then creates. The server checks every cell again.
 */
export function ReviewTable({
  databaseTitle,
  columns,
  rows,
  busy,
  error,
  onCreate,
  onDecline,
}: {
  databaseTitle: string
  columns: ReviewColumn[]
  rows: ReviewRow[]
  busy: boolean
  error: string | null
  onCreate: (rows: ReviewedRow[]) => void
  onDecline: () => void
}) {
  const { t } = useTranslation('tasks')
  const hintId = useId()
  const [drafts, setDrafts] = useState<DraftRow[]>(() =>
    rows.map((r) => ({
      key: nextKey++,
      title: r.title,
      cells: Object.fromEntries(columns.map((c) => [c.name, draftOf(c, r.values[c.name])])),
      flags: r.flags ?? {},
      written: r.written ?? {},
    })),
  )

  const patch = (key: number, change: Partial<DraftRow>) =>
    setDrafts((list) => list.map((r) => (r.key === key ? { ...r, ...change } : r)))

  const submit = () =>
    onCreate(
      drafts.map((r) => ({
        title: r.title.trim(),
        values: Object.fromEntries(
          columns.map((c) => [c.name, valueOf(c, r.cells[c.name] ?? '')]).filter(([, v]) => v !== null),
        ),
      })),
    )

  return (
    <section className="flex flex-col gap-2 rounded-md border border-amber-500/60 p-3 text-sm" aria-label={t('review.title')}>
      <h4 className="font-medium">{t('review.title')}</h4>
      <p id={hintId} className="text-xs text-muted-foreground">
        {t('review.intro', { count: drafts.length, database: databaseTitle || t('task.untitled') })}
      </p>
      <div className="overflow-x-auto">
        <table className="w-full border-collapse text-xs" aria-describedby={hintId}>
          <thead>
            <tr>
              <th scope="col" className="sr-only">
                #
              </th>
              <th scope="col" className="px-1 py-1 text-left font-medium">
                {t('review.titleColumn')}
              </th>
              {columns.map((c) => (
                <th key={c.name} scope="col" className="px-1 py-1 text-left font-medium">
                  {c.name}
                </th>
              ))}
              <th scope="col" className="sr-only">
                {t('review.removeRow', { n: '' })}
              </th>
            </tr>
          </thead>
          <tbody>
            {drafts.map((r, i) => (
              <tr key={r.key} className="border-t border-border align-top">
                <td className="px-1 py-1 text-muted-foreground">{i + 1}</td>
                <td className="px-1 py-1">
                  <input
                    aria-label={t('review.cell', { n: i + 1, column: t('review.titleColumn') })}
                    value={r.title}
                    onChange={(e) => patch(r.key, { title: e.target.value })}
                    className="w-full min-w-28 rounded border border-input bg-background px-1 py-0.5"
                  />
                </td>
                {columns.map((c) => (
                  <td key={c.name} className="px-1 py-1">
                    <Cell
                      column={c}
                      label={t('review.cell', { n: i + 1, column: c.name })}
                      value={r.cells[c.name] ?? ''}
                      flag={r.flags[c.name]}
                      written={r.written[c.name]}
                      onChange={(v) => {
                        // A corrected cell is no longer to check.
                        const { [c.name]: _drop, ...flags } = r.flags
                        patch(r.key, { cells: { ...r.cells, [c.name]: v }, flags })
                      }}
                    />
                  </td>
                ))}
                <td className="px-1 py-1">
                  <Button
                    type="button"
                    variant="ghost"
                    size="icon-sm"
                    aria-label={t('review.removeRow', { n: i + 1 })}
                    onClick={() => setDrafts((list) => list.filter((x) => x.key !== r.key))}
                  >
                    <X size={12} aria-hidden />
                  </Button>
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
      {drafts.length === 0 && <p className="text-xs text-muted-foreground">{t('review.noRows')}</p>}
      {error && (
        <p role="alert" className="text-destructive">
          {error}
        </p>
      )}
      <div className="flex justify-end gap-2">
        <Button type="button" variant="ghost" size="sm" onClick={onDecline} disabled={busy}>
          {t('review.decline')}
        </Button>
        <Button type="button" size="sm" onClick={submit} disabled={busy || drafts.length === 0}>
          {t('review.create', { count: drafts.length })}
        </Button>
      </div>
    </section>
  )
}

function Cell({
  column,
  label,
  value,
  flag,
  written,
  onChange,
}: {
  column: ReviewColumn
  label: string
  value: Draft
  flag?: ReviewFlag
  written?: string
  onChange: (v: Draft) => void
}) {
  const { t } = useTranslation('tasks')
  const noteId = useId()
  const listId = useId()
  const flagged = flag !== undefined
  const box = `w-full min-w-24 rounded border px-1 py-0.5 bg-background ${
    flagged ? 'border-amber-500 bg-amber-500/10' : 'border-input'
  }`
  const note = flagged ? (
    <span id={noteId} className="mt-0.5 block text-[10px] text-amber-700 dark:text-amber-400">
      {t(`review.flag_${flag}`)}
      {written ? ` · ${t('review.read', { text: written })}` : ''}
    </span>
  ) : null
  if (column.type === 'boolean') {
    return (
      <>
        <input
          type="checkbox"
          aria-label={label}
          aria-describedby={flagged ? noteId : undefined}
          checked={value === true}
          onChange={(e) => onChange(e.target.checked)}
          className="size-4 accent-primary"
        />
        {note}
      </>
    )
  }
  const type = column.type === 'date' ? 'date' : 'text'
  return (
    <>
      <input
        type={type}
        aria-label={label}
        aria-describedby={flagged ? noteId : undefined}
        aria-invalid={flag === 'ambiguous_date' || flag === 'invalid_number' ? true : undefined}
        inputMode={column.type === 'number' ? 'decimal' : undefined}
        list={column.options.length > 0 ? listId : undefined}
        value={String(value)}
        onChange={(e) => onChange(e.target.value)}
        className={box}
      />
      {column.options.length > 0 && (
        <datalist id={listId}>
          {column.options.map((o) => (
            <option key={o} value={o} />
          ))}
        </datalist>
      )}
      {note}
    </>
  )
}
