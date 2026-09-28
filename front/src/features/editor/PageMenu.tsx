import { MoreHorizontal, Download, Upload, MoveHorizontal, History } from 'lucide-react'
import { useRef } from 'react'
import { toast } from 'sonner'
import { useTranslation } from 'react-i18next'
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
  const { t } = useTranslation('editor')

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
      toast.success(t('pageMenu.exportedMarkdown'))
    } catch {
      toast.error(t('pageMenu.exportFailed'))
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
      toast.success(t('pageMenu.exportedHtml'))
    } catch {
      toast.error(t('pageMenu.exportFailed'))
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
        toast.success(t('pageMenu.importedMarkdown'))
      } else if (file.name.endsWith('.html') || file.name.endsWith('.htm')) {
        onImportHtml(text)
        toast.success(t('pageMenu.importedHtml'))
      } else {
        toast.error(t('pageMenu.unsupportedFile'))
      }
    } catch {
      toast.error(t('pageMenu.importFailed'))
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
              aria-label={t('pageMenu.ariaLabel')}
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
                  {t('pageMenu.fullWidth')}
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
                  {t('history.title')}
                </DropdownMenuItem>
              </DropdownMenuGroup>
              <DropdownMenuSeparator />
            </>
          )}
          <DropdownMenuGroup>
            <DropdownMenuLabel>{t('pageMenu.export')}</DropdownMenuLabel>
            <DropdownMenuItem onClick={handleExportMarkdown}>
              <Download size={14} className="mr-2" />
              {/* eslint-disable-next-line devotion/no-ui-literal -- file format name, the same in every language */}
              Markdown (.md)
            </DropdownMenuItem>
            <DropdownMenuItem onClick={handleExportHtml}>
              <Download size={14} className="mr-2" />
              {/* eslint-disable-next-line devotion/no-ui-literal -- file format name, the same in every language */}
              HTML (.html)
            </DropdownMenuItem>
            <DropdownMenuItem onClick={handleExportPdf}>
              <Download size={14} className="mr-2" />
              {t('pageMenu.pdf')}
            </DropdownMenuItem>
          </DropdownMenuGroup>
          <DropdownMenuSeparator />
          <DropdownMenuGroup>
            <DropdownMenuLabel>{t('pageMenu.import')}</DropdownMenuLabel>
            <DropdownMenuItem onClick={handleImportClick}>
              <Upload size={14} className="mr-2" />
              {t('pageMenu.importFile')}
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
