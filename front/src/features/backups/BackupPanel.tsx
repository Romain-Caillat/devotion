import { useEffect, useState } from 'react'
import { AlertTriangle, CloudCheck, CloudOff } from 'lucide-react'
import { getBackupStatus, type BackupStatus } from '@/lib/api'
import { errorMessage } from '@/lib/utils'
import { describeBackup, TONE_CLASS } from './BackupStatusIndicator'

const REFRESH_MS = 60 * 1000

/** Settings section with the full backup state reported by the server. */
export function BackupPanel() {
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
        .catch((e) => !cancelled && setError(errorMessage(e, 'Could not read the backup status')))
    load()
    const timer = setInterval(load, REFRESH_MS)
    return () => {
      cancelled = true
      clearInterval(timer)
    }
  }, [])

  const described = status ? describeBackup(status) : null
  const Icon = described?.tone === 'ok' ? CloudCheck : described?.tone === 'error' ? AlertTriangle : CloudOff

  return (
    <div className="space-y-3">
      <p className="text-sm text-muted-foreground">
        The server makes an encrypted backup of all your data on a schedule. Archives are written to
        the folder set by DEVOTION_BACKUP_HOST_DIR on the server.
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
              {status.archiveCount} backup{status.archiveCount === 1 ? '' : 's'} on disk, the latest{' '}
              {status.keep} kept, one every {status.intervalHours} hour
              {status.intervalHours === 1 ? '' : 's'}.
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
