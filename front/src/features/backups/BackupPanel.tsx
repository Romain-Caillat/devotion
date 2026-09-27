import { useEffect, useState } from 'react'
import { AlertTriangle, CloudCheck, CloudOff } from 'lucide-react'
import { getBackupStatus, type BackupStatus } from '@/lib/api'
import { useTranslation } from 'react-i18next'
import { apiErrorMessage } from '@/lib/errorMessages'
import { describeBackup, TONE_CLASS } from './BackupStatusIndicator'

const REFRESH_MS = 60 * 1000

/** Settings section with the full backup state reported by the server. */
export function BackupPanel() {
  const { t } = useTranslation('backups')
  const [status, setStatus] = useState<BackupStatus | null>(null)
  const [error, setError] = useState<string | null>(null)

  useEffect(() => {
    let cancelled = false
    const load = () =>
      getBackupStatus()
        .then((s) => {
          if (cancelled) return
          setStatus(s)
          setError(null)
        })
        .catch((e) => !cancelled && setError(apiErrorMessage(e, 'backups') ?? t('panel.loadFailed')))
    load()
    const timer = setInterval(load, REFRESH_MS)
    return () => {
      cancelled = true
      clearInterval(timer)
    }
  }, [t])

  const described = status ? describeBackup(status) : null
  const Icon = described?.tone === 'ok' ? CloudCheck : described?.tone === 'error' ? AlertTriangle : CloudOff

  return (
    <div className="space-y-3">
      <p className="text-sm text-muted-foreground">
        {t('panel.intro')}
      </p>
      {status && described && (
        <div role="status" data-testid="backup-panel" data-tone={described.tone} className="space-y-1">
          <p className={`flex items-center gap-1.5 text-sm font-medium ${TONE_CLASS[described.tone]}`}>
            <Icon size={16} aria-hidden />
            {described.label}
          </p>
          <p className="text-sm text-muted-foreground">{described.detail}</p>
          {status.configured && (
            <p className="text-xs text-muted-foreground">
              {t('panel.schedule', {
                archives: t('panel.archives', { count: status.archiveCount }),
                kept: status.keep,
                every: t('panel.every', { count: status.intervalHours }),
              })}
            </p>
          )}
        </div>
      )}
      {error && (
        <p role="alert" className="text-sm text-destructive">
          {error}
        </p>
      )}
    </div>
  )
}
