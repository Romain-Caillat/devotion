import { useState } from 'react'
import { Download } from 'lucide-react'
import { toast } from 'sonner'
import { Button } from '@/components/ui/button'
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
 * platform/export-data — Settings section that downloads everything the
 * user owns as a zip (Markdown pages, CSV databases, original files).
 * The warning that the file is readable by anyone who has it sits right
 * above the Download button, so it is read before the click.
 */
export function ExportDataPanel() {
  const [busy, setBusy] = useState(false)

  async function runExport() {
    setBusy(true)
    try {
      const { blob, fileName, missingFiles } = await downloadDataExport()
      saveBlob(blob, fileName)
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
    <div className="flex flex-col gap-3 text-sm">
      <p className="text-muted-foreground">
        Downloads a zip of everything you own: pages as Markdown, databases as CSV and your
        uploaded files as they are. Pages others shared with you are not included.
      </p>
      <p className="text-muted-foreground">
        <strong className="text-foreground">The zip is not encrypted.</strong> Anyone who gets the
        file can read all of it, including content Devotion keeps protected. This is not a backup:
        it cannot be restored into Devotion.
      </p>
      <div>
        <Button onClick={() => void runExport()} disabled={busy}>
          <Download aria-hidden />
          {busy ? 'Preparing…' : 'Download'}
        </Button>
      </div>
    </div>
  )
}
