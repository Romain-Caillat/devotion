import { useEffect, useState } from 'react'
import { AlertTriangle, CloudCheck, CloudOff } from 'lucide-react'
import { getBackupStatus, type BackupStatus } from '@/lib/api'

const REFRESH_MS = 5 * 60 * 1000
// English like the rest of the UI until platform/translate-the-interface lands.
const RELATIVE_FORMAT = new Intl.RelativeTimeFormat('en', { numeric: 'auto' })

function ago(iso: string, now: number): string {
  const diffMs = Date.parse(iso) - now
  const hours = diffMs / 3_600_000
  if (Math.abs(hours) < 1) return RELATIVE_FORMAT.format(Math.round(diffMs / 60_000), 'minute')
  if (Math.abs(hours) < 48) return RELATIVE_FORMAT.format(Math.round(hours), 'hour')
  return RELATIVE_FORMAT.format(Math.round(hours / 24), 'day')
}

type Tone = 'ok' | 'warn' | 'error'

/** What the sidebar says about backups, from the server's last runs. */
export function describeBackup(
  status: BackupStatus,
  now = Date.now(),
): { tone: Tone; label: string; detail: string } {
  if (!status.configured) {
    return {
      tone: 'warn',
      label: 'Backups off',
      detail: 'Nothing is being backed up. Set DEVOTION_BACKUP_PASSPHRASE on the server.',
    }
  }
  const success = status.lastSuccessAt ? Date.parse(status.lastSuccessAt) : null
  const attempt = status.lastAttemptAt ? Date.parse(status.lastAttemptAt) : null
  if (status.lastError && attempt !== null && (success === null || attempt > success)) {
    return {
      tone: 'error',
      label: 'Backup failed',
      detail: status.lastSuccessAt
        ? `${status.lastError} — last good backup ${ago(status.lastSuccessAt, now)}.`
        : status.lastError,
    }
  }
  if (success === null || !status.lastSuccessAt) {
    return { tone: 'warn', label: 'No backup yet', detail: 'The first backup runs shortly after the server starts.' }
  }
  const staleAfterMs = status.intervalHours * 2 * 3_600_000
  if (now - success > staleAfterMs) {
    return {
      tone: 'warn',
      label: `Last backup ${ago(status.lastSuccessAt, now)}`,
      detail: 'Backups have stopped running. Check the server logs.',
    }
  }
  return {
    tone: 'ok',
    label: `Backed up ${ago(status.lastSuccessAt, now)}`,
    detail: `${status.archiveCount} backup${status.archiveCount === 1 ? '' : 's'} kept.`,
  }
}

export const TONE_CLASS: Record<Tone, string> = {
  ok: 'text-muted-foreground',
  warn: 'text-amber-600 dark:text-amber-400',
  error: 'text-destructive',
}

/**
 * Sidebar line with the backup state. `onlyProblems` hides it while
 * backups are healthy, so the sidebar only speaks up when something
 * needs attention (the full state lives in Settings).
 */
export function BackupStatusIndicator({ onlyProblems = false }: { onlyProblems?: boolean }) {
  const [status, setStatus] = useState<BackupStatus | null>(null)

  useEffect(() => {
    let cancelled = false
    const load = () =>
      getBackupStatus()
        .then((s) => !cancelled && setStatus(s))
        // A failed status call says nothing about the backups themselves.
        .catch(() => {})
    load()
    const timer = setInterval(load, REFRESH_MS)
    return () => {
      cancelled = true
      clearInterval(timer)
    }
  }, [])

  if (!status) return null
  const { tone, label, detail } = describeBackup(status)
  if (onlyProblems && tone === 'ok') return null
  const Icon = tone === 'ok' ? CloudCheck : tone === 'error' ? AlertTriangle : CloudOff
  return (
    <div
      role="status"
      title={detail}
      data-testid="backup-status"
      data-tone={tone}
      className={`mt-1 flex items-center gap-1.5 px-2 py-1 text-xs ${TONE_CLASS[tone]}`}
    >
      <Icon size={14} aria-hidden />
      <span className="truncate">{label}</span>
      <span className="sr-only">{detail}</span>
    </div>
  )
}
