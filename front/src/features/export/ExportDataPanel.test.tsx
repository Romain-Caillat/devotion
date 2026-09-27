import { fireEvent, render, screen, waitFor } from '@testing-library/react'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { downloadDataExport } from '@/lib/api'
import { ExportDataPanel } from './ExportDataPanel'

vi.mock('@/lib/api', async (importOriginal) => ({
  ...(({ ApiError, tooManyAttemptsMessage }) => ({ ApiError, tooManyAttemptsMessage }))(
    await importOriginal<typeof import('@/lib/api')>(),
  ),
  downloadDataExport: vi.fn(),
}))

const { toastError } = vi.hoisted(() => ({ toastError: vi.fn() }))
vi.mock('sonner', () => ({
  toast: { success: vi.fn(), warning: vi.fn(), error: toastError },
}))

describe('ExportDataPanel', () => {
  beforeEach(() => {
    vi.mocked(downloadDataExport).mockReset()
    toastError.mockReset()
    URL.createObjectURL = vi.fn(() => 'blob:export')
    URL.revokeObjectURL = vi.fn()
  })

  it('shows the unencrypted-file warning and downloads only on click', async () => {
    vi.mocked(downloadDataExport).mockResolvedValue({
      blob: new Blob(['zip']),
      fileName: 'devotion-export-20260925-101500.zip',
      missingFiles: 0,
    })
    const clicked = vi.spyOn(HTMLAnchorElement.prototype, 'click').mockImplementation(() => {})
    render(<ExportDataPanel />)

    expect(screen.getByText(/not encrypted/i)).toBeInTheDocument()
    expect(downloadDataExport).not.toHaveBeenCalled()

    fireEvent.click(screen.getByRole('button', { name: 'Download' }))
    await waitFor(() => expect(clicked).toHaveBeenCalled())
    expect(downloadDataExport).toHaveBeenCalledTimes(1)
    clicked.mockRestore()
  })

  it('says so when the export fails', async () => {
    vi.mocked(downloadDataExport).mockRejectedValue(new Error('boom'))
    render(<ExportDataPanel />)

    fireEvent.click(screen.getByRole('button', { name: 'Download' }))
    await waitFor(() => expect(toastError).toHaveBeenCalled())
  })
})
