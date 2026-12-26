import { MoreHorizontal, Download, Upload, MoveHorizontal, History } from 'lucide-react'
import { useRef, useState } from 'react'
import { toast } from 'sonner'
import { useTranslation } from 'react-i18next'
import type { PageWidth } from '@/lib/types'
import { escapeHtml } from './PlateEditor'
import {
  AlertDialog,
  AlertDialogAction,
  AlertDialogCancel,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogTitle,
} from '@/components/ui/alert-dialog'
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
  /** The page takes no change: no import. */
  readOnly?: boolean
  onImportMarkdown: (markdown: string) => Promise<void> | void
  onImportHtml: (html: string) => Promise<void> | void
  /** Omitted → the width toggle is hidden (read-only pages). */
  pageWidth?: PageWidth
  onPageWidthChange?: (width: PageWidth) => void
  /** Omitted → no history entry (share-link surface). */
  onOpenHistory?: () => void
}

/**
 * Three-dot menu in the page header exposing import/export actions.
 * - Export: serializes current page content to markdown, html, or triggers print for PDF
 * - Import: reads a .md or .html file and, once confirmed, replaces the
 *   editor content
 */
export function PageMenu({
  title,
  onExportMarkdown,
  onExportHtml,
  readOnly = false,
  onImportMarkdown,
  onImportHtml,
  pageWidth,
  onPageWidthChange,
  onOpenHistory,
}: PageMenuProps) {
  const importInputRef = useRef<HTMLInputElement>(null)
  const { t } = useTranslation(['editor', 'common'])
  const [pendingFile, setPendingFile] = useState<File | null>(null)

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

  const handleFileChosen = (e: React.ChangeEvent<HTMLInputElement>) => {
    const file = e.target.files?.[0]
    e.target.value = ''
    if (!file) return
    if (/\.(md|markdown|html?)$/.test(file.name)) setPendingFile(file)
    else toast.error(t('pageMenu.unsupportedFile'))
  }

  const handleImport = async (file: File) => {
    setPendingFile(null)
    try {
      const text = await file.text()
      if (/\.html?$/.test(file.name)) {
        await onImportHtml(text)
        toast.success(t('pageMenu.importedHtml'))
      } else {
        await onImportMarkdown(text)
        toast.success(t('pageMenu.importedMarkdown'))
      }
    } catch {
      toast.error(t('pageMenu.importFailed'))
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
          {!readOnly && (
            <>
              <DropdownMenuSeparator />
              <DropdownMenuGroup>
                <DropdownMenuLabel>{t('pageMenu.import')}</DropdownMenuLabel>
                <DropdownMenuItem onClick={handleImportClick}>
                  <Upload size={14} className="mr-2" />
                  {t('pageMenu.importFile')}
                </DropdownMenuItem>
              </DropdownMenuGroup>
            </>
          )}
        </DropdownMenuContent>
      </DropdownMenu>
      <input
        ref={importInputRef}
        type="file"
        accept=".md,.markdown,.html,.htm"
        onChange={handleFileChosen}
        className="hidden"
        data-testid="page-import-input"
      />
      <AlertDialog
        open={pendingFile !== null}
        onOpenChange={(open) => {
          if (!open) setPendingFile(null)
        }}
      >
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>{t('pageMenu.importConfirmTitle')}</AlertDialogTitle>
            <AlertDialogDescription>
              {t('pageMenu.importConfirmBody', { file: pendingFile?.name ?? '' })}
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel>{t('common:actions.cancel')}</AlertDialogCancel>
            <AlertDialogAction
              variant="destructive"
              onClick={() => {
                if (pendingFile) void handleImport(pendingFile)
              }}
            >
              {t('pageMenu.importConfirm')}
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </>
  )
}
