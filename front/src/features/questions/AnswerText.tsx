import { Database, FileText, LayoutDashboard, Rows3 } from 'lucide-react'
import { useTranslation } from 'react-i18next'
import { answerParts, type Citation } from '@/lib/questions'

const ICONS = { entry: Rows3, page: FileText, database: Database, dashboard: LayoutDashboard } as const

/** One cited block, as a link that opens it. */
export function CitationLink({ citation, onOpen }: { citation: Citation; onOpen: (c: Citation) => void }) {
  const { t } = useTranslation('questions')
  const Icon = ICONS[citation.kind]
  const title = citation.title.trim() || t('cite.untitled')
  return (
    <button
      type="button"
      onClick={() => onOpen(citation)}
      aria-label={t('cite.open', { title })}
      title={t(`cite.${citation.kind}`)}
      className="mx-0.5 inline-flex max-w-full items-center gap-1 rounded border border-border bg-muted/50 px-1.5 py-0 align-baseline text-xs text-foreground hover:bg-muted focus:outline-none focus-visible:ring-1 focus-visible:ring-ring pointer-coarse:py-1"
    >
      <Icon size={11} aria-hidden className="shrink-0 text-muted-foreground" />
      <span className="truncate">{title}</span>
    </button>
  )
}

/**
 * An answer's text with its citations as links. While it streams
 * (`pending`), markers are hidden until the citations arrive.
 */
export function AnswerText({
  text,
  citations,
  pending = false,
  onOpen,
}: {
  text: string
  citations: Citation[]
  pending?: boolean
  onOpen: (c: Citation) => void
}) {
  const parts = answerParts(text, citations, pending)
  return (
    <p className="whitespace-pre-wrap break-words text-sm leading-relaxed">
      {parts.map((p, i) =>
        p.type === 'text' ? (
          <span key={i}>{p.text}</span>
        ) : (
          <CitationLink key={i} citation={p.citation} onOpen={onOpen} />
        ),
      )}
    </p>
  )
}
