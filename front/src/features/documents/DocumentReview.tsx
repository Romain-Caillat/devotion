import { useTranslation } from 'react-i18next'
import { FileText } from 'lucide-react'
import { Input } from '@/components/ui/input'
import { resolveServerUrl } from '@/lib/serverOrigin'
import type { Confidence, OfferedColumn, OfferedDatabase, ReceivedDocument } from '@/lib/documents'

export interface ReviewDraft {
  databaseId: string
  title: string
  values: Record<string, unknown>
}

interface DocumentReviewProps {
  received: ReceivedDocument
  databases: OfferedDatabase[]
  draft: ReviewDraft
  /** Marks from the model: what the person should check. */
  unsure: { database: boolean; title: boolean; columns: Set<string> }
  reason: string
  onChangeDatabase: (id: string) => void
  onChange: (draft: ReviewDraft) => void
}

function CheckMark({ show }: { show: boolean }) {
  const { t } = useTranslation('documents')
  if (!show) return null
  return (
    <span className="ml-2 rounded bg-amber-100 px-1.5 py-0.5 text-xs font-medium text-amber-900 dark:bg-amber-900/40 dark:text-amber-200">
      {t('review.toCheck')}
    </span>
  )
}

function FieldInput({
  column,
  value,
  onChange,
  id,
}: {
  column: OfferedColumn
  value: unknown
  onChange: (v: unknown) => void
  id: string
}) {
  const { t } = useTranslation('documents')
  switch (column.type) {
    case 'boolean':
      return (
        <input
          id={id}
          type="checkbox"
          className="size-4"
          checked={value === true}
          onChange={(e) => onChange(e.target.checked)}
        />
      )
    case 'number':
      return (
        <Input
          id={id}
          type="number"
          inputMode="decimal"
          step="any"
          value={value === undefined || value === null ? '' : String(value)}
          onChange={(e) => onChange(e.target.value)}
        />
      )
    case 'date':
      return (
        <Input
          id={id}
          type="date"
          value={typeof value === 'string' ? value.slice(0, 10) : ''}
          onChange={(e) => onChange(e.target.value)}
        />
      )
    case 'select':
      if (column.options?.length) {
        return (
          <select
            id={id}
            className="h-8 w-full rounded-md border border-input bg-transparent px-2 text-sm"
            value={typeof value === 'string' ? value : ''}
            onChange={(e) => onChange(e.target.value || undefined)}
          >
            <option value="">{t('review.noValue')}</option>
            {column.options.map((o) => (
              <option key={o} value={o}>
                {o}
              </option>
            ))}
          </select>
        )
      }
      break
    case 'multi-select': {
      if (!column.options?.length) break
      const chosen = Array.isArray(value) ? (value as string[]) : []
      return (
        <div id={id} role="group" className="flex flex-wrap gap-1">
          {column.options.map((o) => {
            const on = chosen.includes(o)
            return (
              <button
                key={o}
                type="button"
                aria-pressed={on}
                className={`rounded-full border px-2 py-0.5 text-xs ${
                  on ? 'border-primary bg-primary text-primary-foreground' : 'border-border'
                }`}
                onClick={() => onChange(on ? chosen.filter((c) => c !== o) : [...chosen, o])}
              >
                {o}
              </button>
            )
          })}
        </div>
      )
    }
    default:
      break
  }
  return (
    <Input
      id={id}
      value={typeof value === 'string' ? value : value === undefined || value === null ? '' : String(value)}
      onChange={(e) => onChange(e.target.value)}
    />
  )
}

/**
 * capture/photograph-documents — the validation screen: the document
 * beside the entry the model proposes, every field it was unsure of
 * marked "to check", the database changeable.
 */
export function DocumentReview({
  received,
  databases,
  draft,
  unsure,
  reason,
  onChangeDatabase,
  onChange,
}: DocumentReviewProps) {
  const { t } = useTranslation('documents')
  const db = databases.find((d) => d.id === draft.databaseId) ?? databases[0]
  const url = resolveServerUrl(received.file.signedUrl)
  const image = received.file.mimeType.startsWith('image/')

  return (
    <div className="grid gap-4 md:grid-cols-2">
      <div className="flex min-h-40 items-center justify-center overflow-hidden rounded-lg border border-border bg-muted/40">
        {image ? (
          <img src={url} alt={t('review.previewAlt')} className="max-h-[60vh] w-full object-contain" />
        ) : (
          <a
            href={url}
            target="_blank"
            rel="noreferrer"
            className="flex flex-col items-center gap-2 p-6 text-sm underline"
          >
            <FileText size={32} aria-hidden />
            {t('review.openDocument', { name: received.file.filename })}
          </a>
        )}
      </div>
      <div className="flex flex-col gap-3">
        <div className="flex flex-col gap-1">
          <label htmlFor="doc-database" className="text-xs font-medium text-muted-foreground">
            {t('review.database')}
            <CheckMark show={unsure.database} />
          </label>
          <select
            id="doc-database"
            className="h-8 w-full rounded-md border border-input bg-transparent px-2 text-sm"
            value={db?.id ?? ''}
            onChange={(e) => onChangeDatabase(e.target.value)}
          >
            {databases.map((d) => (
              <option key={d.id} value={d.id}>
                {d.name || t('review.untitledDatabase')}
              </option>
            ))}
          </select>
          {reason && <p className="text-xs text-muted-foreground">{reason}</p>}
        </div>
        <div className="flex flex-col gap-1">
          <label htmlFor="doc-title" className="text-xs font-medium text-muted-foreground">
            {t('review.title')}
            <CheckMark show={unsure.title} />
          </label>
          <Input id="doc-title" value={draft.title} onChange={(e) => onChange({ ...draft, title: e.target.value })} />
        </div>
        {db?.columns.map((col, i) => {
          const id = `doc-field-${i}`
          return (
            <div key={col.name} className="flex flex-col gap-1">
              <label htmlFor={id} className="text-xs font-medium text-muted-foreground">
                {col.name}
                <CheckMark show={unsure.columns.has(col.name)} />
              </label>
              <FieldInput
                id={id}
                column={col}
                value={draft.values[col.name]}
                onChange={(v) => onChange({ ...draft, values: { ...draft.values, [col.name]: v } })}
              />
            </div>
          )
        })}
      </div>
    </div>
  )
}

/** The fields to mark, from the model's confidence. */
export function unsureColumns(confidence: Record<string, Confidence>): Set<string> {
  return new Set(Object.entries(confidence).filter(([, c]) => c === 'unsure').map(([k]) => k))
}
