import { fireEvent, render, screen, waitFor } from '@testing-library/react'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { downloadDataExport } from '@/lib/api'
import { ExportDataButton } from './ExportDataButton'

vi.mock('@/lib/api', () => ({
  downloadDataExport: vi.fn(),
}))

const { toastError } = vi.hoisted(() => ({ toastError: vi.fn() }))
vi.mock('sonner', () => ({
  toast: { success: vi.fn(), warning: vi.fn(), error: toastError },
}))

describe('ExportDataButton', () => {
  beforeEach(() => {
    vi.mocked(downloadDataExport).mockReset()
    toastError.mockReset()
    URL.createObjectURL = vi.fn(() => 'blob:export')
    URL.revokeObjectURL = vi.fn()
  })

  it('downloads only after the unencrypted-file warning is confirmed', async () => {
    vi.mocked(downloadDataExport).mockResolvedValue({
      blob: new Blob(['zip']),
      fileName: 'devotion-export-20260925-101500.zip',
      missingFiles: 0,
    })
    const clicked = vi.spyOn(HTMLAnchorElement.prototype, 'click').mockImplementation(() => {})
    render(<ExportDataButton />)

    fireEvent.click(screen.getByRole('button', { name: /export my data/i }))
    expect(screen.getByText(/not encrypted/i)).toBeInTheDocument()
    expect(downloadDataExport).not.toHaveBeenCalled()

    fireEvent.click(screen.getByRole('button', { name: 'Download' }))
    await waitFor(() => expect(clicked).toHaveBeenCalled())
    expect(downloadDataExport).toHaveBeenCalledTimes(1)
    clicked.mockRestore()
  })

  it('says so when the export fails', async () => {
    vi.mocked(downloadDataExport).mockRejectedValue(new Error('boom'))
    render(<ExportDataButton />)

    fireEvent.click(screen.getByRole('button', { name: /export my data/i }))
    fireEvent.click(screen.getByRole('button', { name: 'Download' }))
    await waitFor(() => expect(toastError).toHaveBeenCalled())
  })
})
