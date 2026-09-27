import { useEffect, useState } from 'react'
import { AlertTriangle, CloudCheck, CloudOff } from 'lucide-react'
import { useTranslation } from 'react-i18next'
import { i18n } from '@/i18n'
import { getBackupStatus, type BackupStatus } from '@/lib/api'
import { formatRelativeTime } from '@/lib/format'
import { codeText } from '@/lib/errorMessages'

const REFRESH_MS = 5 * 60 * 1000

type Tone = 'ok' | 'warn' | 'error'

/**
 * What the sidebar says about backups, from the server's last runs, in
 * the language on screen (read at call time: call it while rendering).
 * A failure is said from its code (`lastErrorCode`); the server's
 * English `lastError` is for the operator and never shown.
 */
export function describeBackup(
  status: BackupStatus,
  now = Date.now(),
): { tone: Tone; label: string; detail: string } {
  const t = i18n.getFixedT(null, 'backups')
  const ago = (iso: string) => formatRelativeTime(iso, now)
  if (!status.configured) {
    return { tone: 'warn', label: t('status.off'), detail: t('status.offDetail') }
  }
  const success = status.lastSuccessAt ? Date.parse(status.lastSuccessAt) : null
  const attempt = status.lastAttemptAt ? Date.parse(status.lastAttemptAt) : null
  if (status.lastError && attempt !== null && (success === null || attempt > success)) {
    const error = codeText(status.lastErrorCode, status.lastErrorParams) ?? t('status.failedUnknown')
    return {
      tone: 'error',
      label: t('status.failed'),
      detail: status.lastSuccessAt
        ? t('status.failedDetail', { error, when: ago(status.lastSuccessAt) })
        : error,
    }
  }
  if (success === null || !status.lastSuccessAt) {
    return { tone: 'warn', label: t('status.none'), detail: t('status.noneDetail') }
  }
  const staleAfterMs = status.intervalHours * 2 * 3_600_000
  if (now - success > staleAfterMs) {
    return {
      tone: 'warn',
      label: t('status.stale', { when: ago(status.lastSuccessAt) }),
      detail: t('status.staleDetail'),
    }
  }
  return {
    tone: 'ok',
    label: t('status.ok', { when: ago(status.lastSuccessAt) }),
    detail: t('status.okDetail', { count: status.archiveCount }),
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
  // Re-render on a language change: describeBackup reads it.
  useTranslation('backups')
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
