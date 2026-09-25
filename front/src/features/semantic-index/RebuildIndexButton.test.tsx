import { fireEvent, render, screen, waitFor } from '@testing-library/react'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { getSemanticIndexStatus, rebuildSemanticIndex, type SemanticIndexStatus } from '@/lib/api'
import { RebuildIndexButton } from './RebuildIndexButton'

vi.mock('@/lib/api', () => ({
  getSemanticIndexStatus: vi.fn(),
  rebuildSemanticIndex: vi.fn(),
}))

const idle: SemanticIndexStatus = {
  running: false,
  progress: 0,
  startedAt: null,
  finishedAt: null,
  failed: false,
}

describe('RebuildIndexButton', () => {
  beforeEach(() => {
    vi.mocked(getSemanticIndexStatus).mockReset()
    vi.mocked(rebuildSemanticIndex).mockReset()
  })

  it('starts a rebuild only on confirmation and follows it to the end', async () => {
    vi.mocked(getSemanticIndexStatus)
      .mockResolvedValueOnce(idle)
      .mockResolvedValueOnce({ ...idle, running: true, progress: 0.5, startedAt: '2026-09-25T10:00:00Z' })
      .mockResolvedValue({
        ...idle,
        progress: 1,
        startedAt: '2026-09-25T10:00:00Z',
        finishedAt: '2026-09-25T10:00:03Z',
      })
    vi.mocked(rebuildSemanticIndex).mockResolvedValue({
      ...idle,
      running: true,
      progress: 0.1,
      startedAt: '2026-09-25T10:00:00Z',
    })
    render(<RebuildIndexButton />)

    fireEvent.click(screen.getByRole('button', { name: /rebuild search index/i }))
    await waitFor(() => expect(getSemanticIndexStatus).toHaveBeenCalledTimes(1))
    expect(rebuildSemanticIndex).not.toHaveBeenCalled()

    fireEvent.click(screen.getByRole('button', { name: 'Rebuild' }))
    await waitFor(() => expect(screen.getByRole('progressbar')).toHaveAttribute('aria-valuenow', '10'))
    await waitFor(() => expect(screen.getByRole('progressbar')).toHaveAttribute('aria-valuenow', '50'), {
      timeout: 3000,
    })
    await waitFor(() => expect(screen.getByText(/last rebuilt/i)).toBeInTheDocument(), { timeout: 3000 })
    expect(screen.queryByRole('progressbar')).not.toBeInTheDocument()
    expect(rebuildSemanticIndex).toHaveBeenCalledTimes(1)
  })

  it('says when the last rebuild failed', async () => {
    vi.mocked(getSemanticIndexStatus).mockResolvedValue({
      ...idle,
      failed: true,
      startedAt: '2026-09-25T10:00:00Z',
      finishedAt: '2026-09-25T10:00:03Z',
    })
    render(<RebuildIndexButton />)
    fireEvent.click(screen.getByRole('button', { name: /rebuild search index/i }))
    await waitFor(() => expect(screen.getByText(/last rebuild failed/i)).toBeInTheDocument())
  })
})
