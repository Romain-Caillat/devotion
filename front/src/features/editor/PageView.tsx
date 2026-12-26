import { useCallback, useEffect, useRef, useState } from 'react'
import { useLocation, useParams } from 'react-router'
import { useTranslation } from 'react-i18next'
import { Table2 } from 'lucide-react'
import { apiErrorMessage, apiErrorText } from '@/lib/errorMessages'
import { i18n } from '@/i18n'
import {
  createDatabase,
  createLinkedView,
  createPage,
  getBlockGql,
  getPage,
  movePage,
  updateBlock,
  updateEntryValues,
  type PageRevision,
} from '@/lib/api'
import { createPageIn, writesQueued } from '@/features/offline/writes'
import { parseSchema } from '@/features/database/schema'
import { PageHistoryDialog } from './PageHistoryDialog'
import { restorableColumnNames, valuesRestorePatch } from './pageHistory'
import { blockContent, blockCover, blockIcon, blockPageWidth, type Block } from '@/lib/types'
import { EntryPropertiesHeader } from '@/features/database/EntryPropertiesHeader'
import { blockTitle, toastError } from '@/lib/utils'
import { useDocumentTitle } from '@/lib/documentTitle'
import { PlateEditor, type PlateEditorHandle } from './PlateEditor'
import { PagePicker } from './PagePicker'
import { PageSkeleton } from './PageSkeleton'
import { PageIcon } from './PageIcon'
import { PageCover } from './PageCover'
import { PageMenu } from './PageMenu'
import type { DevotionEditor } from './plate-editor-kit'
import type { PagePickerKind } from '@/components/ui/slash-node'
import { AgentTouchMark } from '@/features/agents/AgentTouchMark'
import { Breadcrumbs } from '@/features/sidebar/Breadcrumbs'
import { ShareDialog, useEffectiveRole } from '@/features/permissions'
import { ReadOnlyBadge } from '@/components/ReadOnlyBadge'
import { Button } from '@/components/ui/button'
import { effectiveAtLeast, isConfirmedReader } from '@/lib/types'
import { toast } from 'sonner'
import { flush, queueSave, serializeField } from '@/lib/saveQueue'
import { SaveIndicator } from './SaveIndicator'
import { VaultVersionMarker } from '@/features/offline/VaultVersionMarker'
import type { Value } from 'platejs'
import { LinkedViewPlugin } from '@/components/editor/plugins/linked-view-kit'
import { flushEditor } from './editorFlush'
import { insertBlockAtCaret } from '@/components/editor/transforms'

/**
 * editor/embed-editable-pages — the page a slash command was typed in:
 * the event's editor may be an embedded page's, whose body belongs to
 * another page than the one open.
 */
function hostPageOf(editor: DevotionEditor | undefined, fallback: string): string {
  try {
    return editor?.getOption(LinkedViewPlugin, 'hostPageId') ?? fallback
  } catch {
    return fallback
  }
}

const AUTOSAVE_DELAY = 500

function buildInitialContent(
  content: Value | undefined,
  pageId: string,
  pages: Block[],
): Value | undefined {
  const childPages = pages
    .filter((p) => p.parentId === pageId)
    .sort((a, b) => a.sortOrder - b.sortOrder)

  if (childPages.length === 0) return content

  const nodes = content && content.length > 0 ? [...content] : []

  // Find which child pages already have a page_link block
  const linkedIds = new Set<string>()
  for (const node of nodes) {
    if ((node as { type?: string }).type === 'page_link') {
      const pid = (node as { pageId?: string }).pageId
      if (pid) linkedIds.add(pid)
    }
  }

  // Append page_link blocks for child pages not yet in content
  for (const child of childPages) {
    if (!linkedIds.has(child.id)) {
      nodes.push({
        type: 'page_link',
        pageId: child.id,
        title: blockTitle(child),
        children: [{ text: '' }],
      } as unknown as Value[number])
    }
  }

  return nodes.length > 0 ? nodes : undefined
}

/**
 * Scroll to a block anchored by its `#block-N` URL hash and highlight
 * it briefly. Extracted from the mount-side effect so the effect reads
 * as "after load, if there's a block hash, scroll to it" without the
 * DOM-walk body inline.
 *
 * KNOWN LIMITATION: this uses a DOM walk by index rather than a stable
 * block ID, so it only targets top-level blocks (#block-0, #block-3,
 * etc.). Anchors to nested blocks (#block-1-2) work only if the first
 * path segment exists at root level. A future story should either:
 *   - stamp every rendered block with data-devotion-block-id and look
 *     up by id, or
 *   - resolve the path via editor.api.node(path) and call
 *     ReactEditor.toDOMNode(editor, node) to get a stable element.
 */
function scrollToBlockAnchor(hash: string, pageId: string | undefined): void {
  const pathParts = hash.slice('#block-'.length).split('-').map(Number)
  const firstIndex = pathParts[0]
  if (Number.isNaN(firstIndex)) {
    console.warn('[block-anchor] invalid hash format:', hash)
    return
  }
  const editorEl = document.querySelector('[data-slate-editor]')
  if (!editorEl) {
    console.warn('[block-anchor] editor not mounted yet')
    return
  }
  const blocks = editorEl.querySelectorAll(':scope > [data-slate-node="element"]')
  const target = blocks[firstIndex] as HTMLElement | undefined
  if (!target) {
    console.warn(
      `[block-anchor] could not find block at index ${firstIndex} in page ${pageId}`,
      { blockCount: blocks.length, pathParts },
    )
    return
  }
  const prefersReducedMotion = window.matchMedia('(prefers-reduced-motion: reduce)').matches
  target.scrollIntoView({
    behavior: prefersReducedMotion ? 'auto' : 'smooth',
    block: 'center',
  })
  target.style.transition = 'background-color 0.3s'
  target.style.backgroundColor = 'var(--muted)'
  setTimeout(() => {
    target.style.backgroundColor = ''
  }, 1500)
}

interface PageViewProps {
  onPageUpdated?: (block: Block) => void
  onPageCreated?: (block: Block) => void
  pages?: Block[]
  onSelectPage?: (id: string) => void
  /**
   * Story 4.4 — read-only guest surface. Suppresses every editing
   * affordance (Share button, slash-menu sub-page creation, title
   * autosave) and renders the editor + title statically.
   */
  readOnly?: boolean
  /**
   * Story 4.4 — explicit block id override for the guest surface,
   * which mounts this view outside the `/page/:id` route (no `:id`
   * route param). When provided, takes precedence over `useParams`.
   */
  blockId?: string
}

export function PageView({
  onPageUpdated,
  onPageCreated,
  pages = [],
  onSelectPage,
  readOnly: readOnlyProp = false,
  blockId,
}: PageViewProps) {
  const { t } = useTranslation(['editor', 'common', 'linkedViews'])
  const { id: routeId } = useParams<{ id: string }>()
  const id = blockId ?? routeId
  // `location.state.focusTitle` is set by `App.handleRenamePage` so we
  // can focus the title input deterministically on first render —
  // replaces the old `setTimeout(100) + window event` race.
  const location = useLocation() as { state?: { focusTitle?: boolean } | null }
  const [page, setPage] = useState<Block | null>(null)
  const [loading, setLoading] = useState(true)
  const [error, setError] = useState<string | null>(null)
  const [title, setTitle] = useState('')
  const titleRef = useRef<HTMLInputElement>(null)
  const isNewPage = useRef(false)
  const lastSavedTitle = useRef('')
  const editorRef = useRef<PlateEditorHandle>(null)

  // Story 2.3: when the loaded page is a database entry (parent is a
  // collection), we fetch the parent once and render the Properties
  // Header between the title and the editor. Kept as a separate fetch
  // (not plumbed through the main GraphQL query) because ordinary pages
  // never need this data and urql caches the parent across reloads.
  const [parentCollection, setParentCollection] = useState<Block | null>(null)
  // Story 4.3 — Share dialog state. The trigger button renders only
  // when the caller has ≥ Admin on this page (server-resolved).
  const [shareOpen, setShareOpen] = useState(false)
  const effectiveRole = useEffectiveRole(id ?? null)
  const canShare = effectiveAtLeast(effectiveRole, 'admin')
  const reader = isConfirmedReader(effectiveRole)
  const readOnly = readOnlyProp || reader
  const [historyOpen, setHistoryOpen] = useState(false)
  const canRestore = !readOnly && effectiveAtLeast(effectiveRole, 'editor')

  useEffect(() => {
    if (!id) return
    setLoading(true)
    setError(null)
    setParentCollection(null)
    getPage(id)
      .then((p) => {
        setPage(p)
        const t = blockTitle(p, '')
        setTitle(t)
        lastSavedTitle.current = t
        if (t === '') {
          isNewPage.current = true
        }
        // Detect entry-vs-plain-page by fetching the parent block if any.
        if (p.parentId) {
          getBlockGql(p.parentId)
            .then((parent) => {
              if (parent.type === 'collection') setParentCollection(parent)
            })
            .catch(() => {
              // Silent — plain pages have no properties header, and a
              // transient parent-fetch failure shouldn't block the main
              // page render.
            })
        }
      })
      .catch((e) => setError(apiErrorMessage(e, 'editor') ?? i18n.t('editor:pageView.loadFailed')))
      .finally(() => setLoading(false))
  }, [id])

  useEffect(() => {
    if (loading) return
    // Either: this is a freshly created page (auto-focus title for the
    // user to type a name), OR the rename action navigated here with
    // `state.focusTitle = true`. Both code paths land in the same
    // focus call so PageView only owns one behavior.
    const shouldFocus = isNewPage.current || location.state?.focusTitle === true
    if (shouldFocus && titleRef.current) {
      titleRef.current.focus()
      titleRef.current.select()
      isNewPage.current = false
    }
  }, [loading, location.state])

  // After the page loads, if the URL has a block anchor hash, scroll to
  // it and highlight briefly. See `scrollToBlockAnchor` for the known
  // DOM-walk limitation.
  useEffect(() => {
    if (loading || !page) return
    const hash = window.location.hash
    if (!hash.startsWith('#block-')) return
    const timer = setTimeout(() => scrollToBlockAnchor(hash, id), 300)
    return () => clearTimeout(timer)
  }, [loading, page, id])

  // Keep the latest onPageUpdated in a ref so the autosave effect doesn't
  // need it in its dependency array — including the callback directly
  // would restart the 500ms timer on every parent re-render.
  const onPageUpdatedRef = useRef(onPageUpdated)
  useEffect(() => {
    onPageUpdatedRef.current = onPageUpdated
  }, [onPageUpdated])

  // Keyed by the loaded page, not the route: while the next page loads,
  // `id` already points at it but `title` still belongs to this one.
  const pageId = page?.id
  const currentPageIdRef = useRef(pageId)
  useEffect(() => {
    currentPageIdRef.current = pageId
  }, [pageId])
  useEffect(() => {
    if (readOnly || !pageId) return
    const currentTitle = title
    if (currentTitle === lastSavedTitle.current) return
    queueSave(
      {
        blockId: pageId,
        field: 'title',
        value: currentTitle,
        base: serializeField('title', lastSavedTitle.current),
      },
      {
        delay: AUTOSAVE_DELAY,
        onSaved: (updated) => {
          if (currentPageIdRef.current === updated.id) {
            lastSavedTitle.current = currentTitle
            setPage(updated)
          }
          // Read the latest callback through the ref — avoids stale
          // closure on `onPageUpdated` without forcing the effect to
          // restart when the parent re-renders.
          onPageUpdatedRef.current?.(updated)
        },
      },
    )
  }, [pageId, title, readOnly])

  // Leaving the page (or switching to another) sends a pending rename
  // at once, so the sidebar shows it and nothing is lost.
  useEffect(() => {
    if (!pageId) return
    return () => {
      void flush(pageId, 'title')
    }
  }, [pageId])

  // Listen for sub-page creation from slash menu. `movePage` is now a
  // static import at the top of this file rather than a dynamic
  // `import('@/lib/api')` — the old dynamic form was a leftover from a
  // code-split that never got implemented, and it hid the dependency
  // from the bundler for no benefit.
  useEffect(() => {
    if (!id) return
    const handler = async (e: Event) => {
      const detail = (e as CustomEvent).detail
      try {
        const host = hostPageOf(detail?.editor, id)
        // platform/work-offline — offline, the sub-page is queued with
        // its parent (one create, no move) and opens from the outbox.
        const moved = writesQueued([host])
          ? await createPageIn(host)
          : await movePage((await createPage()).id, host, Date.now())
        onPageCreated?.(moved)
        if (detail?.editor) {
          insertBlockAtCaret(
            detail.editor,
            { type: 'page_link', pageId: moved.id, title: '', children: [{ text: '' }] },
          )
        }
      } catch {
        // Sub-page creation failed — best-effort, no toast yet
      }
    }
    window.addEventListener('devotion:create-subpage', handler)
    return () => window.removeEventListener('devotion:create-subpage', handler)
  }, [id, onPageCreated])

  // Listen for database creation from slash menu. Created with the
  // parent set from the start (POST /blocks/collections { parentId }) so
  // permission inheritance is acquired for free — no create-then-move.
  useEffect(() => {
    if (!id) return
    const handler = async (e: Event) => {
      const detail = (e as CustomEvent).detail
      try {
        const collection = await createDatabase(hostPageOf(detail?.editor, id))
        onPageCreated?.(collection)
        if (detail?.editor) {
          // Replaces the empty line "/database" was typed in rather
          // than leaving it above the database (see insertBlockAtCaret).
          insertBlockAtCaret(
            detail.editor,
            { type: 'database_view', collectionId: collection.id, children: [{ text: '' }] },
          )
        }
        // 🔴 The 500ms autosave debounce plus an unmount cleanup that
        // only clears the pending timer (never flushes it) means a
        // navigation right after this insert would leave the marker
        // unsaved while the collection itself already exists — an
        // orphaned database with nothing in the page pointing at it.
        // Force the save now, synchronously with the insert.
        await flushEditor(detail?.editor)
      } catch (err) {
        // A silent failure here is indistinguishable from "the slash
        // menu item does nothing": no database, no marker, no feedback.
        // Surface it stickily — the user's intent was dropped.
        toastError(apiErrorMessage(err, 'editor') ?? i18n.t('editor:pageView.createDatabaseFailed'))
      }
    }
    window.addEventListener('devotion:create-database', handler)
    return () => window.removeEventListener('devotion:create-database', handler)
  }, [id, onPageCreated])

  // Listen for "Link to page" from slash menu
  // (also "Embedded page": same picker, different block inserted; and
  // an embedded page's "Change page", which passes `onPick`).
  const [pagePicker, setPagePicker] = useState<{
    editor: DevotionEditor
    position: { top: number; left: number }
    kind: PagePickerKind
    onPick?: (page: Block) => void
  } | null>(null)

  useEffect(() => {
    const handler = (e: Event) => {
      const detail = (e as CustomEvent<{
        editor: DevotionEditor
        position: { top: number; left: number }
        kind?: PagePickerKind
        onPick?: (page: Block) => void
      }>).detail
      setPagePicker({
        editor: detail.editor,
        position: detail.position,
        kind: detail.kind ?? 'page_link',
        onPick: detail.onPick,
      })
    }
    window.addEventListener('devotion:link-to-page', handler)
    return () => window.removeEventListener('devotion:link-to-page', handler)
  }, [])

  const handlePagePicked = useCallback((pickedPage: Block) => {
    // databases/embed-linked-views — the picked database is shown here
    // through a new linked view, created before its marker is inserted
    // and saved at once (same orphan trap as a nested database).
    if (pagePicker?.onPick) {
      pagePicker.onPick(pickedPage)
      setPagePicker(null)
      return
    }
    if (pagePicker?.kind === 'linked_view') {
      const editor = pagePicker.editor
      setPagePicker(null)
      if (!id) return
      void createLinkedView(hostPageOf(editor, id), pickedPage.id)
        .then(async (view) => {
          insertBlockAtCaret(
            editor,
            { type: 'linked_view', linkedViewId: view.id, children: [{ text: '' }] },
          )
          await flushEditor(editor)
        })
        .catch((err) => toastError(apiErrorText(err, t('linkedViews:toast.createFailed'))))
      return
    }
    if (pagePicker?.editor) {
      insertBlockAtCaret(
        pagePicker.editor,
        // editor/embed-editable-pages — an embedded page is stored as
        // `synced_block` (see `TEmbeddedPageElement`).
        pagePicker.kind === 'embedded_page'
          ? { type: 'synced_block', sourcePageId: pickedPage.id, children: [{ text: '' }] }
          : { type: 'page_link', pageId: pickedPage.id, title: blockTitle(pickedPage), children: [{ text: '' }] },
      )
    }
    setPagePicker(null)
  }, [pagePicker, id, t])

  // Listen for page navigation from page_link blocks
  useEffect(() => {
    const handler = (e: Event) => {
      const { pageId } = (e as CustomEvent).detail
      onSelectPage?.(pageId)
    }
    window.addEventListener('devotion:navigate-page', handler)
    return () => window.removeEventListener('devotion:navigate-page', handler)
  }, [onSelectPage])

  // editor/restore-page-history — a restore is an ordinary edit: the
  // body is replaced in the live editor (peers see it, the save queue
  // sends it), the title goes through its autosave, entry values
  // through their usual PATCH. The state it replaces stays in history.
  const handleRestore = useCallback(
    async (revision: PageRevision) => {
      if (!page) return
      const restored = revision.properties
      try {
        // Save what is still pending first, so the state being replaced
        // is itself in the history and the restore can be undone.
        await Promise.all([flush(page.id, 'title'), editorRef.current?.flushSave()])
        setTitle(restored.title ?? '')
        await editorRef.current?.replaceWithValue((restored.content ?? []) as Value)
        await editorRef.current?.flushSave()
        if (parentCollection) {
          const schema = parseSchema(parentCollection.properties)
          const names = schema.kind === 'ok' ? restorableColumnNames(schema.value) : []
          const patch = valuesRestorePatch(
            page.properties.values as Record<string, unknown> | undefined,
            restored.values,
            names,
          )
          if (Object.keys(patch).length > 0) {
            const updated = await updateEntryValues(page.id, patch)
            setPage(updated)
            onPageUpdated?.(updated)
          }
        }
        toast.success(t('pageView.versionRestored'))
      } catch (err) {
        toastError(apiErrorMessage(err, 'editor') ?? t('pageView.restoreFailed'))
      }
    },
    [page, parentCollection, onPageUpdated, t],
  )

  // The tab names the page as its title field shows it, live while it
  // is typed; nothing of a page still loading or that could not open.
  const shownPage = loading || error ? null : page
  useDocumentTitle(shownPage ? title || t('common:untitled') : null, {
    icon: shownPage ? blockIcon(shownPage) : null,
  })

  if (loading) {
    return <PageSkeleton />
  }

  if (error) {
    return (
      <div className="flex flex-1 items-center justify-center text-muted-foreground">
        <p>{error}</p>
      </div>
    )
  }

  if (!page) {
    return (
      <div className="flex flex-1 items-center justify-center text-muted-foreground">
        {t('pageView.notFound')}
      </div>
    )
  }

  const pageWidth = blockPageWidth(page)

  return (
    <div className="flex-1 overflow-y-auto px-4 py-8 max-md:pb-24 md:px-24 md:py-12">
      {pagePicker && (
        pagePicker.kind === 'linked_view' ? (
          <PagePicker
            // Readable databases only: the tree lists nested ones too.
            pages={pages.filter((p) => p.type === 'collection')}
            position={pagePicker.position}
            onSelect={handlePagePicked}
            onClose={() => setPagePicker(null)}
            placeholder={t('common:search.databasePlaceholder')}
            emptyLabel={t('linkedViews:picker.empty')}
            untitledLabel={t('common:untitledDatabase')}
            icon={<Table2 size={14} className="shrink-0 text-muted-foreground" />}
          />
        ) : pagePicker.kind === 'embedded_page' ? (
          <PagePicker
            // Pages with a body, other than the one it is put into.
            pages={pages.filter(
              (p) => p.type === 'page' && p.id !== hostPageOf(pagePicker.editor, id ?? ''),
            )}
            position={pagePicker.position}
            onSelect={handlePagePicked}
            onClose={() => setPagePicker(null)}
            placeholder={t('embeddedPage.pickerPlaceholder')}
          />
        ) : (
          <PagePicker
            pages={pages}
            position={pagePicker.position}
            onSelect={handlePagePicked}
            onClose={() => setPagePicker(null)}
          />
        )
      )}
      <div className={pageWidth === 'normal' ? 'mx-auto max-w-[720px]' : 'w-full'}>
        {id && onSelectPage && (
          <Breadcrumbs pageId={id} pages={pages} onSelectPage={onSelectPage} />
        )}
        {id && <AgentTouchMark blockId={id} className="mb-1" />}
        <PageCover
          pageId={page.id}
          cover={blockCover(page)}
          readOnly={readOnly}
          onChange={(newCover) => {
            if (!id) return
            updateBlock(id, { cover: newCover ?? '' })
              .then((updated) => {
                setPage(updated)
                onPageUpdated?.(updated)
              })
              .catch(() => {
                toast.error(t('pageView.coverFailed'), { duration: Infinity })
              })
          }}
        />
        <div className="mb-2 mt-4 flex items-center justify-between">
          {readOnly ? (
            <span className="p-1 text-5xl leading-none" aria-hidden="true">
              {blockIcon(page)}
            </span>
          ) : (
            <PageIcon
              icon={blockIcon(page)}
              size="lg"
              ariaLabel={t('pageView.setIcon')}
              onChange={(newIcon) => {
                if (!id) return
                updateBlock(id, { icon: newIcon ?? '' })
                  .then((updated) => {
                    setPage(updated)
                    onPageUpdated?.(updated)
                  })
                  .catch(() => {
                    toast.error(t('pageView.iconFailed'), { duration: Infinity })
                  })
              }}
            />
          )}
          <div className="flex items-center gap-1">
            <VaultVersionMarker blockId={page.id} className="mr-1" />
            {!readOnly && <SaveIndicator />}
            {reader && !readOnlyProp && <ReadOnlyBadge />}
            {canShare && id && (
              <Button
                variant="ghost"
                size="sm"
                onClick={() => setShareOpen(true)}
                data-testid="page-share-trigger"
              >
                {t('pageView.share')}
              </Button>
            )}
            <PageMenu
              title={title || t('common:untitled')}
              readOnly={readOnly}
              onExportMarkdown={() => editorRef.current?.serializeMarkdown() ?? ''}
              onExportHtml={() => editorRef.current?.serializeHtml() ?? ''}
              onImportMarkdown={(md) => editorRef.current?.replaceWithMarkdown(md)}
              onImportHtml={(html) => editorRef.current?.replaceWithHtml(html)}
              pageWidth={readOnly ? undefined : pageWidth}
              onOpenHistory={readOnlyProp ? undefined : () => setHistoryOpen(true)}
              onPageWidthChange={(width) => {
                if (!id) return
                updateBlock(id, { pageWidth: width })
                  .then((updated) => {
                    setPage(updated)
                    onPageUpdated?.(updated)
                  })
                  .catch(() => {
                    toast.error(t('pageView.widthFailed'), { duration: Infinity })
                  })
              }}
            />
          </div>
        </div>
        {id && (
          <ShareDialog
            open={shareOpen}
            onOpenChange={setShareOpen}
            objectId={id}
            objectKindLabel="page"
          />
        )}
        {!readOnlyProp && historyOpen && (
          <PageHistoryDialog
            open={historyOpen}
            onOpenChange={setHistoryOpen}
            pageId={page.id}
            canRestore={canRestore}
            onRestore={handleRestore}
          />
        )}
        {readOnly ? (
          <h1 className="-mx-1 w-[calc(100%+0.5rem)] px-1 text-4xl font-bold tracking-tight text-foreground">
            {title || t('common:untitled')}
          </h1>
        ) : (
          <input
            ref={titleRef}
            type="text"
            value={title}
            // setState setters are stable across renders, so we can pass
            // the update inline — no useCallback wrapper needed.
            onChange={(e) => setTitle(e.target.value)}
            placeholder={t('common:untitled')}
            className="-mx-1 w-[calc(100%+0.5rem)] rounded-md border-none bg-transparent px-1 text-4xl font-bold tracking-tight text-foreground outline-none placeholder:text-muted-foreground focus:bg-muted/40"
            aria-label={t('pageView.titleAriaLabel')}
          />
        )}
        {parentCollection && page && (
          <EntryPropertiesHeader
            entry={page}
            parent={parentCollection}
            onEntryUpdated={(updated) => {
              setPage(updated)
              onPageUpdated?.(updated)
            }}
            onParentUpdated={setParentCollection}
            readOnly={readOnly}
          />
        )}
        {/* The editor's side padding hosts the drag handle and the
         *  insert button; the negative margin pushes that padding into
         *  the page gutter so the text lines up with the title. */}
        <div className="-mx-4 mt-6 min-h-[200px] md:-mx-16">
          <PlateEditor
            // Remounted when the reader's role arrives: a live session
            // opened meanwhile is for editors only.
            key={`${id}-${readOnly}`}
            ref={editorRef}
            pageId={id!}
            readOnly={readOnly}
            initialContent={buildInitialContent(
              blockContent<Value[number]>(page) as Value | undefined,
              id!,
              pages,
            )}
          />
        </div>
      </div>
    </div>
  )
}
