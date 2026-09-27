import { render, screen, waitFor } from '@testing-library/react'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { getBackupStatus, type BackupStatus } from '@/lib/api'
import { BackupPanel } from './BackupPanel'
import { BackupStatusIndicator } from './BackupStatusIndicator'

vi.mock('@/lib/api', async (importOriginal) => ({
  ...(({ ApiError, tooManyAttemptsMessage }) => ({ ApiError, tooManyAttemptsMessage }))(
    await importOriginal<typeof import('@/lib/api')>(),
  ),
  getBackupStatus: vi.fn(),
}))

const off: BackupStatus = {
  configured: false,
  intervalHours: 24,
  keep: 14,
  lastAttemptAt: null,
  lastSuccessAt: null,
  lastError: null,
  lastSizeBytes: null,
  archiveCount: 0,
}

function healthy(): BackupStatus {
  const recent = new Date(Date.now() - 3_600_000).toISOString()
  return { ...off, configured: true, lastAttemptAt: recent, lastSuccessAt: recent, archiveCount: 3 }
}

describe('BackupPanel', () => {
  beforeEach(() => {
    vi.mocked(getBackupStatus).mockReset()
  })

  it('shows why nothing is backed up', async () => {
    vi.mocked(getBackupStatus).mockResolvedValue(off)
    render(<BackupPanel />)
    expect(await screen.findByText('Backups off')).toBeInTheDocument()
    expect(screen.getByText(/DEVOTION_BACKUP_PASSPHRASE/)).toBeInTheDocument()
    expect(screen.getByText(/DEVOTION_BACKUP_HOST_DIR/)).toBeInTheDocument()
  })

  it('shows a healthy state with the archive count', async () => {
    vi.mocked(getBackupStatus).mockResolvedValue(healthy())
    render(<BackupPanel />)
    expect(await screen.findByText(/backed up 1 hour ago/i)).toBeInTheDocument()
    expect(screen.getByText(/3 backups on disk/)).toBeInTheDocument()
    expect(screen.getByTestId('backup-panel')).toHaveAttribute('data-tone', 'ok')
  })

  it('says when the status cannot be read', async () => {
    vi.mocked(getBackupStatus).mockRejectedValue(new Error('offline'))
    render(<BackupPanel />)
    expect(await screen.findByRole('alert')).toHaveTextContent('Could not read the backup status')
  })
})

describe('BackupStatusIndicator onlyProblems', () => {
  beforeEach(() => {
    vi.mocked(getBackupStatus).mockReset()
  })

  it('stays hidden while backups are healthy', async () => {
    vi.mocked(getBackupStatus).mockResolvedValue(healthy())
    render(<BackupStatusIndicator onlyProblems />)
    await waitFor(() => expect(getBackupStatus).toHaveBeenCalled())
    await Promise.resolve()
    expect(screen.queryByTestId('backup-status')).not.toBeInTheDocument()
  })

  it('shows up when there is a problem', async () => {
    vi.mocked(getBackupStatus).mockResolvedValue(off)
    render(<BackupStatusIndicator onlyProblems />)
    expect(await screen.findByText('Backups off')).toBeInTheDocument()
  })

  it('keeps showing a healthy state by default', async () => {
    vi.mocked(getBackupStatus).mockResolvedValue(healthy())
    render(<BackupStatusIndicator />)
    expect(await screen.findByTestId('backup-status')).toHaveAttribute('data-tone', 'ok')
  })
})
