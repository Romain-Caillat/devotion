import { render, screen } from '@testing-library/react'
import { describe, it, expect, vi } from 'vitest'
import type { BackupStatus } from '@/lib/api'
import { BackupStatusIndicator, describeBackup } from './BackupStatusIndicator'

const NOW = Date.parse('2026-09-25T12:00:00Z')
const base: BackupStatus = {
  configured: true,
  intervalHours: 24,
  keep: 14,
  lastAttemptAt: null,
  lastSuccessAt: null,
  lastError: null,
  lastSizeBytes: null,
  archiveCount: 0,
}

vi.mock('@/lib/api', async (importOriginal) => ({
  ...(({ ApiError, tooManyAttemptsMessage }) => ({ ApiError, tooManyAttemptsMessage }))(
    await importOriginal<typeof import('@/lib/api')>(),
  ),
  getBackupStatus: vi.fn().mockResolvedValue({
    configured: false,
    intervalHours: 24,
    keep: 14,
    lastAttemptAt: null,
    lastSuccessAt: null,
    lastError: null,
    lastSizeBytes: null,
    archiveCount: 0,
  }),
}))

describe('describeBackup', () => {
  it('warns when backups are not configured', () => {
    expect(describeBackup({ ...base, configured: false }, NOW)).toMatchObject({
      tone: 'warn',
      label: 'Backups off',
    })
  })

  it('reports a recent success quietly', () => {
    const s = { ...base, lastAttemptAt: '2026-09-25T09:00:00Z', lastSuccessAt: '2026-09-25T09:00:00Z', archiveCount: 3 }
    expect(describeBackup(s, NOW)).toMatchObject({ tone: 'ok', label: 'Backed up 3 hours ago' })
  })

  it('flags a failure newer than the last success', () => {
    const s = {
      ...base,
      lastSuccessAt: '2026-09-24T09:00:00Z',
      lastAttemptAt: '2026-09-25T09:00:00Z',
      lastError: 'not enough disk space on /srv/backups: 900 MB needed, 12 MB free',
      lastErrorCode: 'BACKUP_DISK_FULL',
      lastErrorParams: { neededMb: 900, freeMb: 12 },
    }
    const out = describeBackup(s, NOW)
    expect(out.tone).toBe('error')
    // Said from the code in the language on screen; the operator's
    // detail (a server path) stays off the screen.
    expect(out.detail).toContain('Not enough room on the backup disk: 900 MB needed, 12 MB free')
    expect(out.detail).not.toContain('/srv/backups')
  })

  it('warns when the last success is older than two intervals', () => {
    const s = { ...base, lastAttemptAt: '2026-09-20T12:00:00Z', lastSuccessAt: '2026-09-20T12:00:00Z' }
    expect(describeBackup(s, NOW)).toMatchObject({ tone: 'warn', label: 'Last backup 5 days ago' })
  })
})

describe('BackupStatusIndicator', () => {
  it('shows the server-reported state', async () => {
    render(<BackupStatusIndicator />)
    expect(await screen.findByText('Backups off')).toBeInTheDocument()
  })
})
