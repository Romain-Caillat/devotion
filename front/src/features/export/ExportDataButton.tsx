import { useState } from 'react'
import { Download } from 'lucide-react'
import { toast } from 'sonner'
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
import { downloadDataExport } from '@/lib/api'
import { errorMessage } from '@/lib/utils'

/** Hand the browser a file to save. */
function saveBlob(blob: Blob, fileName: string) {
  const url = URL.createObjectURL(blob)
  const link = document.createElement('a')
  link.href = url
  link.download = fileName
  document.body.appendChild(link)
  link.click()
  link.remove()
  // Revoke on the next tick: some browsers start the download async.
  setTimeout(() => URL.revokeObjectURL(url), 0)
}

/**
 * platform/export-data — sidebar entry that downloads everything the
 * user owns as a zip (Markdown pages, CSV databases, original files),
 * after saying plainly that the file is readable by anyone who has it.
 */
export function ExportDataButton() {
  const [open, setOpen] = useState(false)
  const [busy, setBusy] = useState(false)

  async function runExport() {
    setBusy(true)
    try {
      const { blob, fileName, missingFiles } = await downloadDataExport()
      saveBlob(blob, fileName)
      setOpen(false)
      if (missingFiles > 0) {
        toast.warning(
          `Export downloaded, but ${missingFiles} file${missingFiles === 1 ? ' was' : 's were'} missing on the server.`,
        )
      } else {
        toast.success('Export downloaded.')
      }
    } catch (error) {
      toast.error(errorMessage(error, 'Export failed'))
    } finally {
      setBusy(false)
    }
  }

  return (
    <>
      <button
        type="button"
        onClick={() => setOpen(true)}
        className="flex w-full items-center gap-1.5 rounded px-2 py-1 text-left text-xs text-muted-foreground hover:bg-accent hover:text-foreground"
      >
        <Download size={14} aria-hidden />
        <span className="truncate">Export my data</span>
      </button>
      <AlertDialog open={open} onOpenChange={(next) => !busy && setOpen(next)}>
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>Export your data</AlertDialogTitle>
            <AlertDialogDescription>
              Downloads a zip of everything you own: pages as Markdown, databases as CSV and your
              uploaded files as they are. Pages others shared with you are not included.
            </AlertDialogDescription>
            <AlertDialogDescription>
              <strong>The zip is not encrypted.</strong> Anyone who gets the file can read all of
              it, including content Devotion keeps protected. This is not a backup: it cannot be
              restored into Devotion.
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel disabled={busy}>Cancel</AlertDialogCancel>
            <AlertDialogAction onClick={() => void runExport()} disabled={busy}>
              {busy ? 'Preparing…' : 'Download'}
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </>
  )
}
