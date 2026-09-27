import { useState } from 'react'
import { Download } from 'lucide-react'
import { toast } from 'sonner'
import { Trans, useTranslation } from 'react-i18next'
import { Button } from '@/components/ui/button'
import { downloadDataExport } from '@/lib/api'
import { apiErrorMessage } from '@/lib/errorMessages'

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
  const { t } = useTranslation('export')
  const [busy, setBusy] = useState(false)

  async function runExport() {
    setBusy(true)
    try {
      const { blob, fileName, missingFiles } = await downloadDataExport()
      saveBlob(blob, fileName)
      if (missingFiles > 0) {
        toast.warning(t('panel.downloadedMissing', { count: missingFiles }))
      } else {
        toast.success(t('panel.downloaded'))
      }
    } catch (error) {
      toast.error(apiErrorMessage(error, 'export') ?? t('panel.failed'))
    } finally {
      setBusy(false)
    }
  }

  return (
    <div className="flex flex-col gap-3 text-sm">
      <p className="text-muted-foreground">
        {t('panel.intro')}
      </p>
      <p className="text-muted-foreground">
        <Trans
          t={t}
          i18nKey="panel.warning"
          components={{ strong: <strong className="text-foreground" /> }}
        />
      </p>
      <div>
        <Button onClick={() => void runExport()} disabled={busy}>
          <Download aria-hidden />
          {busy ? t('panel.preparing') : t('panel.download')}
        </Button>
      </div>
    </div>
  )
}
