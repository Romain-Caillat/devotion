import { FileText } from 'lucide-react'
import type { Block } from '@/lib/types'
import type { Value } from 'platejs'

interface SubPageLinksProps {
  pageId: string
  pages: Block[]
  content?: Value
  onSelectPage: (id: string) => void
}

export function SubPageLinks({ pageId, pages, content, onSelectPage }: SubPageLinksProps) {
  const children = pages
    .filter((p) => p.parentId === pageId)
    .sort((a, b) => a.sortOrder - b.sortOrder)

  if (children.length === 0) return null

  // Filter out children that already have a page_link block in the editor content
  const linkedIds = new Set<string>()
  if (content) {
    for (const node of content) {
      if ((node as { type?: string }).type === 'page_link') {
        const pageIdAttr = (node as { pageId?: string }).pageId
        if (pageIdAttr) linkedIds.add(pageIdAttr)
      }
    }
  }

  const unlinked = children.filter((c) => !linkedIds.has(c.id))
  if (unlinked.length === 0) return null

  return (
    <>
      {unlinked.map((child) => {
        const title = (child.properties.title as string) || 'Untitled'
        return (
          <button
            key={child.id}
            type="button"
            onClick={() => onSelectPage(child.id)}
            className="my-0.5 flex w-full items-center gap-2.5 rounded-md px-1 py-2 text-base text-foreground transition-colors hover:bg-muted"
          >
            <FileText size={18} className="shrink-0 text-muted-foreground" />
            <span className="truncate">{title}</span>
          </button>
        )
      })}
    </>
  )
}
