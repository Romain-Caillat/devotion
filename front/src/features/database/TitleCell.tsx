import { useEffect, useRef } from 'react'
import { Link } from 'react-router'
import { useTranslation } from 'react-i18next'
import { useEntryPath } from '@/lib/entryPath'
import { updateBlock } from '@/lib/api'
import type { Block } from '@/lib/types'
import { blockTitle } from '@/lib/utils'
import { EntryMenu } from './EntryMenu'
import type { EntryActions } from './useEntryActions'
import { PendingMark } from '@/features/offline/PendingMark'

interface TitleCellProps {
  entry: Block
  /** Entry menu of the row; none when omitted. */
  actions?: EntryActions
}

/**
 * Title cell — special-cased because the title lives on
 * `properties.title` (NOT in `values`). See Story 2.3 §Data Model for
 * the full rationale.
 *
 * Read mode: a router `<Link>` to `/page/{entryId}` (AC5 — clicking the
 * title opens the full page view).
 *
 * The row's entry menu (right-click, long press, Shift+F10) sits on
 * this link only: the other cells are edited in place and keep the
 * browser's own text menu.
 *
 * Renaming happens from the full-page view (the title H1 there edits via
 * `updateBlock`). Inline rename inside the Table is deferred to a
 * follow-up polish — AC4 scopes the Table's click-to-edit to data cells
 * only.
 */
export function TitleCell({ entry, actions }: TitleCellProps) {
  const { t } = useTranslation(['database', 'common'])
  const title = blockTitle(entry, t('common:untitled'))
  const entryPath = useEntryPath()
  return (
    <EntryMenu
      entry={entry}
      {...actions}
      disabled={!actions}
      render={
        <Link
          to={entryPath(entry.id)}
          className="block max-w-full truncate px-3 py-1.5 text-sm text-foreground underline-offset-4 hover:bg-muted hover:underline focus:outline-none focus:ring-2 focus:ring-ring focus:ring-inset"
          aria-label={t('table.openEntryAriaLabel', { title })}
        >
          {title}
          <PendingMark id={entry.id} />
        </Link>
      }
    />
  )
}

interface InlineTitleInputProps {
  value: string
  onChange: (v: string) => void
  onEnter: () => void
  onEscape: () => void
  ariaLabel: string
  autoFocus?: boolean
}

/**
 * Title input used inside InlineNewRow. Raw text input — the commit is
 * orchestrated at the row level (one `createEntry` call covers title +
 * values in a single round-trip).
 */
export function InlineTitleInput({
  value,
  onChange,
  onEnter,
  onEscape,
  ariaLabel,
  autoFocus,
}: InlineTitleInputProps) {
  const { t } = useTranslation('common')
  const ref = useRef<HTMLInputElement>(null)

  useEffect(() => {
    if (autoFocus) {
      requestAnimationFrame(() => ref.current?.focus())
    }
  }, [autoFocus])

  return (
    <input
      ref={ref}
      type="text"
      className="w-full bg-transparent px-3 py-1.5 text-sm focus:outline-none focus:bg-background focus:ring-2 focus:ring-ring focus:ring-inset"
      value={value}
      maxLength={512}
      placeholder={t('untitled')}
      aria-label={ariaLabel}
      onChange={(e) => onChange(e.target.value)}
      onKeyDown={(e) => {
        if (e.key === 'Enter') {
          e.preventDefault()
          onEnter()
        } else if (e.key === 'Escape') {
          e.preventDefault()
          onEscape()
        }
      }}
    />
  )
}

/**
 * Edit an entry's title from elsewhere in the app. Helper exported for
 * the full-page view to keep the update-block call site consistent with
 * the rest of the database feature.
 */
export async function commitEntryTitle(
  entryId: string,
  title: string,
): Promise<Block> {
  // Blank stays blank: each reader's interface says "Untitled".
  return updateBlock(entryId, { title: title.trim() })
}
