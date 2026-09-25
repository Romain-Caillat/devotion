import { MoreHorizontal, Download, Upload, MoveHorizontal, History } from 'lucide-react'
import { useRef } from 'react'
import { toast } from 'sonner'
import { errorMessage } from '@/lib/utils'
import type { PageWidth } from '@/lib/types'
import { escapeHtml } from './PlateEditor'
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuGroup,
  DropdownMenuItem,
  DropdownMenuTrigger,
  DropdownMenuSeparator,
  DropdownMenuLabel,
  DropdownMenuCheckboxItem,
} from '@/components/ui/dropdown-menu'

interface PageMenuProps {
  title: string
  onExportMarkdown: () => string
  onExportHtml: () => string
  onImportMarkdown: (markdown: string) => void
  onImportHtml: (html: string) => void
  /** Omitted → the width toggle is hidden (read-only pages). */
  pageWidth?: PageWidth
  onPageWidthChange?: (width: PageWidth) => void
  /** Omitted → no history entry (share-link surface). */
  onOpenHistory?: () => void
}

/**
 * Three-dot menu in the page header exposing import/export actions.
 * - Export: serializes current page content to markdown, html, or triggers print for PDF
 * - Import: reads a .md or .html file and replaces the editor content
 */
export function PageMenu({
  title,
  onExportMarkdown,
  onExportHtml,
  onImportMarkdown,
  onImportHtml,
  pageWidth,
  onPageWidthChange,
  onOpenHistory,
}: PageMenuProps) {
  const importInputRef = useRef<HTMLInputElement>(null)

  const downloadFile = (filename: string, content: string, mimeType: string) => {
    const blob = new Blob([content], { type: mimeType })
    const url = URL.createObjectURL(blob)
    const a = document.createElement('a')
    a.href = url
    a.download = filename
    a.click()
    URL.revokeObjectURL(url)
  }

  const sanitizedTitle = title.replace(/[^a-z0-9]+/gi, '-').toLowerCase() || 'untitled'

  const handleExportMarkdown = () => {
    try {
      const markdown = onExportMarkdown()
      downloadFile(`${sanitizedTitle}.md`, markdown, 'text/markdown')
      toast.success('Exported as Markdown')
    } catch (e) {
      toast.error(errorMessage(e, 'Export failed'))
    }
  }

  const handleExportHtml = () => {
    try {
      const html = onExportHtml()
      const safeTitle = escapeHtml(title)
      const fullHtml = `<!DOCTYPE html>
<html>
<head>
<meta charset="utf-8">
<title>${safeTitle}</title>
</head>
<body>
<h1>${safeTitle}</h1>
${html}
</body>
</html>`
      downloadFile(`${sanitizedTitle}.html`, fullHtml, 'text/html')
      toast.success('Exported as HTML')
    } catch (e) {
      toast.error(errorMessage(e, 'Export failed'))
    }
  }

  const handleExportPdf = () => {
    // Browser print dialog lets the user save as PDF
    window.print()
  }

  const handleImportClick = () => {
    importInputRef.current?.click()
  }

  const handleImportFile = async (e: React.ChangeEvent<HTMLInputElement>) => {
    const file = e.target.files?.[0]
    if (!file) return
    try {
      const text = await file.text()
      if (file.name.endsWith('.md') || file.name.endsWith('.markdown')) {
        onImportMarkdown(text)
        toast.success('Imported Markdown')
      } else if (file.name.endsWith('.html') || file.name.endsWith('.htm')) {
        onImportHtml(text)
        toast.success('Imported HTML')
      } else {
        toast.error('Unsupported file type. Use .md or .html')
      }
    } catch (err) {
      toast.error(errorMessage(err, 'Import failed'))
    } finally {
      if (importInputRef.current) importInputRef.current.value = ''
    }
  }

  return (
    <>
      <DropdownMenu>
        <DropdownMenuTrigger
          render={
            <button
              type="button"
              className="rounded-md p-1.5 text-muted-foreground hover:bg-muted hover:text-foreground pointer-coarse:p-3"
              aria-label="Page menu"
            />
          }
        >
          <MoreHorizontal size={18} />
        </DropdownMenuTrigger>
        <DropdownMenuContent sheet align="end" className="min-w-48">
          {pageWidth && onPageWidthChange && (
            <>
              <DropdownMenuGroup>
                <DropdownMenuCheckboxItem
                  checked={pageWidth === 'full'}
                  onCheckedChange={(checked) => onPageWidthChange(checked ? 'full' : 'normal')}
                >
                  <MoveHorizontal size={14} className="mr-2" />
                  Full width
                </DropdownMenuCheckboxItem>
              </DropdownMenuGroup>
              <DropdownMenuSeparator />
            </>
          )}
          {onOpenHistory && (
            <>
              <DropdownMenuGroup>
                <DropdownMenuItem onClick={onOpenHistory}>
                  <History size={14} className="mr-2" />
                  Page history
                </DropdownMenuItem>
              </DropdownMenuGroup>
              <DropdownMenuSeparator />
            </>
          )}
          <DropdownMenuGroup>
            <DropdownMenuLabel>Export</DropdownMenuLabel>
            <DropdownMenuItem onClick={handleExportMarkdown}>
              <Download size={14} className="mr-2" />
              Markdown (.md)
            </DropdownMenuItem>
            <DropdownMenuItem onClick={handleExportHtml}>
              <Download size={14} className="mr-2" />
              HTML (.html)
            </DropdownMenuItem>
            <DropdownMenuItem onClick={handleExportPdf}>
              <Download size={14} className="mr-2" />
              PDF (print)
            </DropdownMenuItem>
          </DropdownMenuGroup>
          <DropdownMenuSeparator />
          <DropdownMenuGroup>
            <DropdownMenuLabel>Import</DropdownMenuLabel>
            <DropdownMenuItem onClick={handleImportClick}>
              <Upload size={14} className="mr-2" />
              Import .md or .html
            </DropdownMenuItem>
          </DropdownMenuGroup>
        </DropdownMenuContent>
      </DropdownMenu>
      <input
        ref={importInputRef}
        type="file"
        accept=".md,.markdown,.html,.htm"
        onChange={handleImportFile}
        className="hidden"
      />
    </>
  )
}
