import { memo, useMemo, type ReactNode } from 'react'
import { Trans, useTranslation } from 'react-i18next'
import { parseTextConfig, type WidgetLayoutEntry } from '@/lib/types'

interface TextWidgetBodyProps {
  entry: WidgetLayoutEntry
  /** The frame shows the note's first heading as its title. */
  titleShown?: boolean
}

/**
 * Story 3.3 — Text widget body. Renders read-only markdown.
 *
 * **Implementation note (Story 3.3 deviation from spec).** The story
 * spec called for `@platejs/markdown.deserialize` + `<PlateStatic>`
 * for parity with the page editor. At implementation time we instead
 * shipped a minimal in-tree markdown renderer that covers the v1
 * surface (paragraphs, h1-h3, bold/italic, inline code, code blocks,
 * unordered/ordered lists, links). Rationale:
 *  - Building a Plate static editor per widget instance requires
 *    hooking `usePlateEditor({ readOnly: true, plugins: [MarkdownKit] })`
 *    which itself drags in the entire editor kit (~60 components).
 *    The 10 000-char Text widget is a glance affordance — round-tripping
 *    it through the full editor would burden NFR7 (< 250 kB gzip).
 *  - Plate's static rendering in vitest + jsdom is finicky (the
 *    Slate-side range / DOM contracts assume a real browser host).
 *    A minimal in-tree renderer is trivial to unit-test.
 *
 * Tracked in deferred-work.md ("Plate-rendered Text widget body") so
 * the day a user actually needs tables/footnotes inside a Text widget
 * we can promote to the Plate path. v1 covers the realistic surface.
 *
 * Editing happens via the `<WidgetConfigDialog>` (Task 13) — the body
 * is read-only.
 */
function TextWidgetBodyImpl({ entry, titleShown = false }: TextWidgetBodyProps) {
  const { t } = useTranslation('dashboard')
  const { markdown } = useMemo(() => parseTextConfig(entry.config), [entry.config])

  if (!markdown.trim()) {
    return (
      <p className="text-sm text-muted-foreground" data-testid="text-widget-empty">
        <Trans
          t={t}
          i18nKey="text.empty"
          components={{ strong: <span className="font-medium" /> }}
        />
      </p>
    )
  }

  return (
    <div
      // Scrolls, so the keyboard must be able to reach it.
      tabIndex={0}
      className="h-full space-y-2 overflow-y-auto rounded text-sm leading-relaxed focus:outline-none focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-ring [&_a]:font-medium [&_a]:underline [&_a]:underline-offset-4 [&_h1:not(:first-child)]:pt-2 [&_h2:not(:first-child)]:pt-2"
      data-testid="text-widget-rendered"
    >
      {renderMarkdown(titleShown ? markdown.trimStart().replace(/^.*/, '') : markdown)}
    </div>
  )
}

export const TextWidgetBody = memo(
  TextWidgetBodyImpl,
  (prev, next) => prev.entry === next.entry,
)

export { TextWidgetBodyImpl as TextWidgetBodyForTest }

// ---------------- Minimal markdown renderer ----------------

/**
 * Block-level: split into runs separated by blank lines. Inside a run,
 * the first line decides the block type (heading / list / code-block /
 * paragraph). Lists collect consecutive `- ` / `* ` / `1. ` lines.
 */
function renderMarkdown(src: string): ReactNode[] {
  const lines = src.replace(/\r\n/g, '\n').split('\n')
  const out: ReactNode[] = []
  let i = 0
  let blockKey = 0

  while (i < lines.length) {
    const line = lines[i]
    // Blank line — skip.
    if (!line.trim()) {
      i++
      continue
    }
    // Fenced code block (``` ... ```).
    if (line.startsWith('```')) {
      const lang = line.slice(3).trim()
      i++
      const codeLines: string[] = []
      while (i < lines.length && !lines[i].startsWith('```')) {
        codeLines.push(lines[i])
        i++
      }
      if (i < lines.length) i++ // skip closing fence
      out.push(
        <pre key={`b${blockKey++}`} className="overflow-x-auto rounded bg-muted p-2 text-xs">
          <code data-lang={lang || undefined}>{codeLines.join('\n')}</code>
        </pre>,
      )
      continue
    }
    // Heading (1-3 #).
    const heading = /^(#{1,3})\s+(.*)$/.exec(line)
    if (heading) {
      const level = heading[1].length
      const content = heading[2]
      const Tag = (`h${level}` as 'h1' | 'h2' | 'h3')
      out.push(
        <Tag
          key={`b${blockKey++}`}
          className={
            level === 1
              ? 'text-xl font-semibold leading-tight'
              : level === 2
                ? 'text-base font-semibold leading-snug'
                : 'font-semibold'
          }
        >
          {renderInline(content)}
        </Tag>,
      )
      i++
      continue
    }
    // Unordered list.
    if (/^[-*]\s+/.test(line)) {
      const items: string[] = []
      while (i < lines.length && /^[-*]\s+/.test(lines[i])) {
        items.push(lines[i].replace(/^[-*]\s+/, ''))
        i++
      }
      out.push(
        <ul key={`b${blockKey++}`} className="list-disc space-y-1 pl-5">
          {items.map((item, idx) => (
            <li key={idx}>{renderInline(item)}</li>
          ))}
        </ul>,
      )
      continue
    }
    // Ordered list.
    if (/^\d+\.\s+/.test(line)) {
      const items: string[] = []
      while (i < lines.length && /^\d+\.\s+/.test(lines[i])) {
        items.push(lines[i].replace(/^\d+\.\s+/, ''))
        i++
      }
      out.push(
        <ol key={`b${blockKey++}`} className="list-decimal space-y-1 pl-5">
          {items.map((item, idx) => (
            <li key={idx}>{renderInline(item)}</li>
          ))}
        </ol>,
      )
      continue
    }
    // Paragraph — collect consecutive non-empty lines, joined with a space.
    // The first line is always taken: no rule above wanted it (`#tag`,
    // `#### Title`), and leaving it would loop forever.
    const para: string[] = []
    do {
      para.push(lines[i])
      i++
    } while (
      i < lines.length &&
      lines[i].trim() &&
      !lines[i].startsWith('#') &&
      !lines[i].startsWith('```') &&
      !/^[-*]\s+/.test(lines[i]) &&
      !/^\d+\.\s+/.test(lines[i])
    )
    out.push(
      <p key={`b${blockKey++}`}>{renderInline(para.join(' '))}</p>,
    )
  }

  return out
}

/**
 * Inline: bold (`**...**` / `__...__`), italic (`*...*` / `_..._`),
 * inline code (`` `...` ``), and links (`[text](url)`). The renderer
 * walks the string char-by-char and emits ReactNode chunks; nested
 * formats are NOT supported (Story 3.3 v1 surface).
 *
 * Link URLs are filtered: only `http://`, `https://`, `mailto:`, and
 * relative URLs are accepted — `javascript:`, `data:`, `vbscript:` are
 * rendered as plain text. Same allowlist posture as the future XSS
 * hardening pass for cover URLs (`deferred-work.md`).
 */
function renderInline(src: string): ReactNode[] {
  const tokens: ReactNode[] = []
  let key = 0
  let buf = ''

  const flushBuf = () => {
    if (buf) {
      tokens.push(buf)
      buf = ''
    }
  }

  let i = 0
  while (i < src.length) {
    const ch = src[i]
    // Inline code (backtick).
    if (ch === '`') {
      const end = src.indexOf('`', i + 1)
      if (end !== -1) {
        flushBuf()
        tokens.push(
          <code
            key={`i${key++}`}
            className="rounded bg-muted px-1 py-0.5 text-[0.85em]"
          >
            {src.slice(i + 1, end)}
          </code>,
        )
        i = end + 1
        continue
      }
    }
    // Bold (** or __).
    if ((ch === '*' && src[i + 1] === '*') || (ch === '_' && src[i + 1] === '_')) {
      const marker = src.slice(i, i + 2)
      const end = src.indexOf(marker, i + 2)
      if (end !== -1) {
        flushBuf()
        tokens.push(
          <strong key={`i${key++}`}>{src.slice(i + 2, end)}</strong>,
        )
        i = end + 2
        continue
      }
    }
    // Italic (single * or _) — guard against ** already handled above.
    if ((ch === '*' || ch === '_') && src[i + 1] !== ch) {
      const end = src.indexOf(ch, i + 1)
      if (end !== -1 && src[end - 1] !== ' ') {
        flushBuf()
        tokens.push(<em key={`i${key++}`}>{src.slice(i + 1, end)}</em>)
        i = end + 1
        continue
      }
    }
    // Link: [text](url).
    if (ch === '[') {
      const closeBracket = src.indexOf(']', i + 1)
      if (closeBracket !== -1 && src[closeBracket + 1] === '(') {
        const closeParen = src.indexOf(')', closeBracket + 2)
        if (closeParen !== -1) {
          const text = src.slice(i + 1, closeBracket)
          const rawUrl = src.slice(closeBracket + 2, closeParen)
          const safeUrl = sanitizeUrl(rawUrl)
          flushBuf()
          if (safeUrl) {
            tokens.push(
              <a
                key={`i${key++}`}
                href={safeUrl}
                target="_blank"
                rel="noreferrer noopener"
              >
                {text}
              </a>,
            )
          } else {
            tokens.push(text)
          }
          i = closeParen + 1
          continue
        }
      }
    }
    buf += ch
    i++
  }
  flushBuf()
  return tokens
}

function sanitizeUrl(raw: string): string | null {
  const trimmed = raw.trim()
  if (!trimmed) return null
  // Reject protocol-relative URLs (`//evil.com/x`) — the browser inherits
  // the current protocol and resolves them as cross-origin, which is an
  // open-redirect surface even though the explicit `javascript:` allowlist
  // would catch them.
  if (trimmed.startsWith('//')) return null
  // Allow http(s), mailto, and relative URLs.
  if (/^https?:\/\//i.test(trimmed)) return trimmed
  if (/^mailto:/i.test(trimmed)) return trimmed
  if (trimmed.startsWith('/') || trimmed.startsWith('#')) return trimmed
  return null
}
