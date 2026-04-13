import { useCallback, useEffect, useRef, useState } from 'react'
import { useParams } from 'react-router'
import { createPage, getPage, updateBlock } from '@/lib/api'
import type { Block } from '@/lib/types'
import { PlateEditor, type PlateEditorHandle } from './PlateEditor'
import { PagePicker } from './PagePicker'
import { PageSkeleton } from './PageSkeleton'
import { PageIcon } from './PageIcon'
import { PageCover } from './PageCover'
import { PageMenu } from './PageMenu'
import type { DevotionEditor } from './plate-editor-kit'
import { Breadcrumbs } from '@/features/sidebar/Breadcrumbs'
import { toast } from 'sonner'
import type { Value } from 'platejs'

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
        title: (child.properties.title as string) || 'Untitled',
        children: [{ text: '' }],
      } as unknown as Value[number])
    }
  }

  return nodes.length > 0 ? nodes : undefined
}

interface PageViewProps {
  onPageUpdated?: (block: Block) => void
  onPageCreated?: (block: Block) => void
  pages?: Block[]
  onSelectPage?: (id: string) => void
}

export function PageView({ onPageUpdated, onPageCreated, pages = [], onSelectPage }: PageViewProps) {
  const { id } = useParams<{ id: string }>()
  const [page, setPage] = useState<Block | null>(null)
  const [loading, setLoading] = useState(true)
  const [error, setError] = useState<string | null>(null)
  const [title, setTitle] = useState('')
  const titleRef = useRef<HTMLInputElement>(null)
  const isNewPage = useRef(false)
  const lastSavedTitle = useRef('')
  const editorRef = useRef<PlateEditorHandle>(null)

  useEffect(() => {
    if (!id) return
    setLoading(true)
    setError(null)
    getPage(id)
      .then((p) => {
        setPage(p)
        const t = (p.properties.title as string) || ''
        setTitle(t)
        lastSavedTitle.current = t
        if (t === 'Untitled' || t === '') {
          isNewPage.current = true
        }
      })
      .catch((e) => setError(e.message ?? 'Failed to load page'))
      .finally(() => setLoading(false))
  }, [id])

  useEffect(() => {
    if (isNewPage.current && titleRef.current) {
      titleRef.current.focus()
      titleRef.current.select()
      isNewPage.current = false
    }
  }, [loading])

  // Listen for external requests to focus the title input (inline rename)
  useEffect(() => {
    const handler = (e: Event) => {
      const detail = (e as CustomEvent).detail
      if (detail?.pageId === id && titleRef.current) {
        titleRef.current.focus()
        titleRef.current.select()
      }
    }
    window.addEventListener('devotion:focus-title', handler)
    return () => window.removeEventListener('devotion:focus-title', handler)
  }, [id])

  // After the page loads, if the URL has a block anchor hash, scroll to
  // it and highlight briefly.
  //
  // KNOWN LIMITATION: this uses a DOM walk by index rather than a stable
  // block ID, so it only targets top-level blocks (#block-0, #block-3,
  // etc.). Anchors to nested blocks (#block-1-2) work only if the first
  // path segment exists at root level. A future story should either:
  //   - stamp every rendered block with data-devotion-block-id and look
  //     up by id, or
  //   - resolve the path via editor.api.node(path) and call
  //     ReactEditor.toDOMNode(editor, node) to get a stable element.
  useEffect(() => {
    if (loading || !page) return
    const hash = window.location.hash
    if (!hash.startsWith('#block-')) return
    // Wait a tick for the editor to render, then find the block by path
    const timer = setTimeout(() => {
      const pathStr = hash.slice('#block-'.length)
      const pathParts = pathStr.split('-').map(Number)
      const editorEl = document.querySelector('[data-slate-editor]')
      if (!editorEl) {
        console.warn('[block-anchor] editor not mounted yet')
        return
      }
      const firstIndex = pathParts[0]
      if (Number.isNaN(firstIndex)) {
        console.warn('[block-anchor] invalid hash format:', hash)
        return
      }
      const blocks = editorEl.querySelectorAll(':scope > [data-slate-node="element"]')
      const target = blocks[firstIndex] as HTMLElement | undefined
      if (!target) {
        console.warn(
          `[block-anchor] could not find block at index ${firstIndex} in page ${id}`,
          { blockCount: blocks.length, pathParts },
        )
        return
      }
      target.scrollIntoView({ behavior: 'smooth', block: 'center' })
      target.style.transition = 'background-color 0.3s'
      target.style.backgroundColor = 'var(--muted)'
      setTimeout(() => {
        target.style.backgroundColor = ''
      }, 1500)
    }, 300)
    return () => clearTimeout(timer)
  }, [loading, page, id])

  const handleTitleChange = useCallback(
    (newTitle: string) => {
      setTitle(newTitle)
    },
    [],
  )

  // Keep the latest onPageUpdated in a ref so the autosave effect doesn't
  // need it in its dependency array — including the callback directly
  // would restart the 500ms timer on every parent re-render.
  const onPageUpdatedRef = useRef(onPageUpdated)
  useEffect(() => {
    onPageUpdatedRef.current = onPageUpdated
  }, [onPageUpdated])

  useEffect(() => {
    if (!id || !page) return
    const currentTitle = title
    if (currentTitle === lastSavedTitle.current) return

    const timer = setTimeout(() => {
      updateBlock(id, { title: currentTitle })
        .then((updated) => {
          lastSavedTitle.current = currentTitle
          setPage(updated)
          // Read the latest callback through the ref — avoids stale
          // closure on `onPageUpdated` without forcing the effect to
          // restart when the parent re-renders.
          onPageUpdatedRef.current?.(updated)
        })
        .catch(() => {
          toast.error('Failed to save', { duration: Infinity })
        })
    }, AUTOSAVE_DELAY)

    return () => clearTimeout(timer)
  }, [id, title, page])

  // Listen for sub-page creation from slash menu
  useEffect(() => {
    const handler = async (e: Event) => {
      if (!id) return
      const detail = (e as CustomEvent).detail
      try {
        const subPage = await createPage()
        const { movePage } = await import('@/lib/api')
        const moved = await movePage(subPage.id, id, Date.now())
        onPageCreated?.(moved)

        // Insert a page_link block in the editor content
        if (detail?.editor) {
          const editor = detail.editor
          editor.tf.insertNodes(
            { type: 'page_link', pageId: moved.id, title: 'Untitled', children: [{ text: '' }] },
            { select: true },
          )
        }
      } catch {
        // Sub-page creation failed
      }
    }
    window.addEventListener('devotion:create-subpage', handler)
    return () => window.removeEventListener('devotion:create-subpage', handler)
  }, [id, onPageCreated])

  // Listen for "Link to page" from slash menu
  const [pagePicker, setPagePicker] = useState<{
    editor: DevotionEditor
    position: { top: number; left: number }
  } | null>(null)

  useEffect(() => {
    const handler = (e: Event) => {
      const detail = (e as CustomEvent<{
        editor: DevotionEditor
        position: { top: number; left: number }
      }>).detail
      setPagePicker({ editor: detail.editor, position: detail.position })
    }
    window.addEventListener('devotion:link-to-page', handler)
    return () => window.removeEventListener('devotion:link-to-page', handler)
  }, [])

  const handlePagePicked = useCallback((pickedPage: Block) => {
    if (pagePicker?.editor) {
      pagePicker.editor.tf.insertNodes(
        { type: 'page_link', pageId: pickedPage.id, title: (pickedPage.properties.title as string) || 'Untitled', children: [{ text: '' }] },
        { select: true },
      )
    }
    setPagePicker(null)
  }, [pagePicker])

  // Listen for page navigation from page_link blocks
  useEffect(() => {
    const handler = (e: Event) => {
      const { pageId } = (e as CustomEvent).detail
      onSelectPage?.(pageId)
    }
    window.addEventListener('devotion:navigate-page', handler)
    return () => window.removeEventListener('devotion:navigate-page', handler)
  }, [onSelectPage])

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
        Page not found
      </div>
    )
  }

  return (
    <div className="flex-1 overflow-y-auto px-4 py-8 md:px-12 md:py-12">
      {pagePicker && (
        <PagePicker
          pages={pages}
          position={pagePicker.position}
          onSelect={handlePagePicked}
          onClose={() => setPagePicker(null)}
        />
      )}
      <div className="mx-auto max-w-[720px]">
        {id && onSelectPage && (
          <Breadcrumbs pageId={id} pages={pages} onSelectPage={onSelectPage} />
        )}
        <PageCover
          cover={(page.properties.cover as string) || null}
          onChange={(newCover) => {
            if (!id) return
            updateBlock(id, { cover: newCover ?? '' })
              .then((updated) => {
                setPage(updated)
                onPageUpdated?.(updated)
              })
              .catch(() => {
                toast.error('Failed to update cover', { duration: Infinity })
              })
          }}
        />
        <div className="mb-2 mt-4 flex items-center justify-between">
          <PageIcon
            icon={(page.properties.icon as string) || null}
            size="lg"
            ariaLabel="Set page icon"
            onChange={(newIcon) => {
              if (!id) return
              updateBlock(id, { icon: newIcon ?? '' })
                .then((updated) => {
                  setPage(updated)
                  onPageUpdated?.(updated)
                })
                .catch(() => {
                  toast.error('Failed to update icon', { duration: Infinity })
                })
            }}
          />
          <PageMenu
            title={title || 'Untitled'}
            onExportMarkdown={() => editorRef.current?.serializeMarkdown() ?? ''}
            onExportHtml={() => editorRef.current?.serializeHtml() ?? ''}
            onImportMarkdown={(md) => editorRef.current?.replaceWithMarkdown(md)}
            onImportHtml={(html) => editorRef.current?.replaceWithHtml(html)}
          />
        </div>
        <input
          ref={titleRef}
          type="text"
          value={title}
          onChange={(e) => handleTitleChange(e.target.value)}
          placeholder="Untitled"
          className="w-full border-none bg-transparent text-4xl font-bold tracking-tight text-foreground outline-none placeholder:text-muted-foreground"
          aria-label="Page title"
        />
        <div className="mt-6 min-h-[200px]">
          <PlateEditor
            key={id}
            ref={editorRef}
            pageId={id!}
            initialContent={buildInitialContent(
              Array.isArray(page.properties.content) ? page.properties.content as Value : undefined,
              id!,
              pages,
            )}
          />
        </div>
      </div>
    </div>
  )
}
