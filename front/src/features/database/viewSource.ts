import { createContext, useCallback, useContext } from 'react'
import { useNavigate } from 'react-router'
import { toast } from 'sonner'
import { useEntryPath } from '@/lib/entryPath'
import { i18n } from '@/i18n'
import {
  listFilteredCollectionEntries,
  updateViewConfig,
  type EntryValues,
} from '@/lib/api'
import type { Block, ViewConfig } from '@/lib/types'
import { blockTitle } from '@/lib/utils'
import { createEntryIn, writesQueued } from '@/features/offline/writes'

/**
 * databases/embed-linked-views — where the open view's settings go and
 * what the reader may change, for the five view renderers and the
 * shared database header.
 *
 * The default is a database's own view: settings saved on the
 * `collection-view`, everything editable (the renderers' `readOnly`
 * still governs cells). A linked view swaps the save for its own
 * endpoint and splits the two permissions: settings follow the host
 * page, columns follow the source.
 */
export interface ViewSource {
  /** Persist the open view's settings. */
  saveConfig: (viewBlock: Block, config: ViewConfig) => Promise<Block>
  /** Settings (filters, sorts, grouping, presentation, hidden columns)
   *  may be changed here. False: the controls are hidden, nothing is
   *  saved. */
  canEditConfig: boolean
  /** Columns may be added or edited here (write on the database). */
  canEditSchema: boolean
  /** Set on a linked view: its header shows the source's title as a
   *  link to the source. */
  openSource?: () => void
  /** platform/work-offline — set while offline: what the reader could
   *  change online (`canEdit*` are then false) and why they cannot now.
   *  Those controls stay on screen, disabled, with `reason` as tooltip. */
  structureLocked?: { config: boolean; schema: boolean; reason: string }
}

export const nativeViewSource: ViewSource = {
  saveConfig: (viewBlock, config) => updateViewConfig(viewBlock.id, config),
  canEditConfig: true,
  canEditSchema: true,
}

/** What a reader gets: the view as it was set, nothing to change. */
export const readerViewSource: ViewSource = {
  ...nativeViewSource,
  canEditConfig: false,
  canEditSchema: false,
}

export const ViewSourceContext = createContext<ViewSource>(nativeViewSource)

export function useViewSource(): ViewSource {
  return useContext(ViewSourceContext)
}

/**
 * Create an entry from the open view: in the database (never in the
 * host page), prefilled by the server from the view's filters. An entry
 * the filters then hide does not vanish silently: a message says where
 * it went, with a link to open it. Whether it is hidden is asked of the
 * server with the view's own settings, so the answer is the one the
 * list itself will give.
 */
export function useCreateEntryInView(collection: Block, viewBlock: Block, config: ViewConfig) {
  const navigate = useNavigate()
  const entryPath = useEntryPath()
  return useCallback(
    async (body?: { title?: string; values?: EntryValues }): Promise<Block> => {
      // platform/work-offline — offline, queued (without the view's
      // prefill, which the server computes) and shown at once.
      const queued = writesQueued([collection.id])
      const created = await createEntryIn(collection, body ?? {}, viewBlock.id)
      if (config.filters.length > 0 && !queued) {
        void listFilteredCollectionEntries(collection.id, config)
          .then((shown) => {
            if (shown.some((e) => e.id === created.id)) return
            toast(
              i18n.t('linkedViews:toast.hiddenByFilters', {
                database: blockTitle(collection, i18n.t('common:untitledDatabase')),
              }),
              {
                action: { label: i18n.t('linkedViews:toast.open'), onClick: () => navigate(entryPath(created.id)) },
              },
            )
          })
          .catch(() => {
            /* the entry exists; only the hint is lost */
          })
      }
      return created
    },
    [collection, viewBlock.id, config, navigate, entryPath],
  )
}
