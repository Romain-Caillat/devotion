import { useNavigate } from 'react-router'
import { useTranslation } from 'react-i18next'
import { Image as ImageIcon } from 'lucide-react'
import { useEntryPath } from '@/lib/entryPath'
import { blockCover, type Block, type Property } from '@/lib/types'
import { blockTitle } from '@/lib/utils'
import { CellRenderer } from './cells'
import { pickPreviews } from './cardPreviews'
import { useSignedFileUrl } from '@/lib/fileUrls'
import { EntryMenu } from './EntryMenu'
import type { EntryActions } from './useEntryActions'

interface GalleryCardProps {
  entry: Block
  schema: Property[]
  /** Entry menu (right-click, long press, Shift+F10); none when omitted. */
  actions?: EntryActions
}

/**
 * Story 2.7 — one card in the Gallery grid. Pure-presentational.
 *
 * Layout: cover (16:9 aspect) → title → up to 3 property previews.
 * Cover is read from `properties.cover` via `blockCover()` (already
 * set by the full-page editor's `PageCover`); when null, render a
 * neutral placeholder icon. The whole card is a `<button>` that
 * navigates to the entry's full page on click, and carries the shared
 * entry menu.
 */
export function GalleryCard({ entry, schema, actions }: GalleryCardProps) {
  const { t } = useTranslation(['databaseLayouts', 'common'])
  const navigate = useNavigate()
  const entryPath = useEntryPath()
  const title = blockTitle(entry, t('common:untitled'))
  const cover = blockCover(entry)
  const coverSrc = useSignedFileUrl(cover, entry.id)
  const previews = pickPreviews(entry, schema)

  return (
    <li role="listitem" className="list-none">
      <EntryMenu
        entry={entry}
        {...actions}
        disabled={!actions}
        render={
          <button
            type="button"
            onClick={() => navigate(entryPath(entry.id))}
            aria-label={t('gallery.cardLabel', { title })}
            className="group flex w-full flex-col overflow-hidden rounded-lg border border-border bg-background text-left shadow-sm transition-all duration-150 hover:border-foreground/20 hover:shadow-sm focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
          >
            <div className="aspect-video w-full overflow-hidden rounded-t-lg bg-muted">
              {cover ? (
                // Cover is decorative — the wrapping <button> already
                // announces the title via aria-label, so a non-empty alt
                // would duplicate the visible title text below
                // (axe-core `image-redundant-alt`).
                <img
                  src={coverSrc}
                  alt=""
                  className="h-full w-full object-cover"
                />
              ) : (
                <div className="flex h-full w-full items-center justify-center" aria-hidden>
                  <ImageIcon className="h-8 w-8 text-muted-foreground" />
                </div>
              )}
            </div>
            <span className="block truncate px-3 pt-2 text-sm font-medium text-foreground">
              {title}
            </span>
            {previews.length > 0 && (
              <dl className="grid grid-cols-[auto_1fr] gap-x-2 px-3 pb-3 pt-1 text-xs text-muted-foreground">
                {previews.map(({ property, value }) => (
                  <div key={property.name} className="contents">
                    <dt className="truncate">{property.name}</dt>
                    <dd className="truncate">
                      <CellRenderer
                        property={property}
                        value={value}
                        onCommit={NOOP}
                        ariaLabel={t('shared.previewLabel', { name: property.name })}
                        variant="card"
                      />
                    </dd>
                  </div>
                ))}
              </dl>
            )}
          </button>
        }
      />
    </li>
  )
}

const NOOP = () => {}
