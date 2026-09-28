import { fireEvent, render, screen, waitFor } from '@testing-library/react'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { ApiError, previewImport, runImport, type ImportPreview } from '@/lib/api'
import { ImportDataPanel } from './ImportDataPanel'

vi.mock('@/lib/api', async (importOriginal) => ({
  ...(({ ApiError, tooManyAttemptsMessage }) => ({ ApiError, tooManyAttemptsMessage }))(
    await importOriginal<typeof import('@/lib/api')>(),
  ),
  previewImport: vi.fn(),
  runImport: vi.fn(),
}))

const { toastError } = vi.hoisted(() => ({ toastError: vi.fn() }))
vi.mock('sonner', () => ({
  toast: { success: vi.fn(), warning: vi.fn(), error: toastError },
}))

const preview: ImportPreview = {
  format: 'notion',
  pages: 2,
  entries: 3,
  files: 1,
  alreadyImported: 0,
  tree: [{ title: 'Home', kind: 'page', rows: 0, children: [{ title: 'Tasks', kind: 'database', rows: 3, children: [] }] }],
  treeTruncated: false,
  databases: [
    {
      key: 'notion:abc',
      title: 'Tasks',
      path: 'Home/Tasks.csv',
      rows: 3,
      titleColumn: 0,
      columns: [
        { index: 0, name: 'Name', inferredType: 'text', type: 'text', samples: ['Buy milk'] },
        { index: 1, name: 'Estimate', inferredType: 'text', type: 'text', samples: ['2', 'soon'] },
        { index: 2, name: 'Notes', inferredType: 'text', type: 'text', samples: [] },
      ],
    },
  ],
  problems: [],
}

async function pickFile() {
  render(<ImportDataPanel />)
  const file = new File(['zip'], 'export.zip', { type: 'application/zip' })
  fireEvent.change(screen.getByLabelText('File to import'), { target: { files: [file] } })
  await screen.findByTestId('import-preview')
  return file
}

describe('ImportDataPanel', () => {
  beforeEach(() => {
    vi.mocked(previewImport).mockReset()
    vi.mocked(runImport).mockReset()
    toastError.mockReset()
  })

  it('imports nothing until confirmed, and sends the column types the user chose', async () => {
    vi.mocked(previewImport).mockResolvedValue(preview)
    vi.mocked(runImport).mockResolvedValue({
      created: { pages: 2, databases: 1, entries: 3, files: 1 },
      alreadyImported: 0,
      problems: [
        {
          path: 'Home/Tasks.csv › row 3',
          code: 'IMPORT_CELL_NOT_A_NUMBER',
          params: { column: 'Estimate', value: 'soon' },
          message: 'server log wording',
        },
      ],
      moreProblems: 0,
      roots: ['r1'],
    })
    const file = await pickFile()
    expect(runImport).not.toHaveBeenCalled()

    fireEvent.change(screen.getByLabelText('Type of Estimate'), { target: { value: 'number' } })
    fireEvent.change(screen.getByLabelText('Type of Notes'), { target: { value: 'skip' } })
    fireEvent.click(screen.getByRole('button', { name: 'Import' }))

    await screen.findByTestId('import-report')
    expect(runImport).toHaveBeenCalledWith(file, {
      databases: {
        'notion:abc': {
          titleColumn: 0,
          columns: [
            { index: 0, type: 'text' },
            { index: 1, type: 'number' },
            { index: 2, type: 'skip' },
          ],
        },
      },
    })
    // What could not be imported is listed, not hidden.
    // Said from its code, in the language on screen, not in the server's words.
    expect(screen.getByTestId('import-problems')).toHaveTextContent('Column “Estimate”: “soon” is not a number')
    expect(screen.getByTestId('import-problems')).not.toHaveTextContent('server log wording')

    // The panel stays on the page: the user can start over with another file.
    fireEvent.click(screen.getByRole('button', { name: 'Import another file' }))
    expect(screen.getByLabelText('File to import')).toBeInTheDocument()
    expect(screen.queryByTestId('import-report')).not.toBeInTheDocument()
  })

  it('says why a file cannot be imported', async () => {
    // A validation refusal with no translated text: the server's English
    // reason stays in the logs, the toast says the file cannot be imported.
    vi.mocked(previewImport).mockRejectedValue(
      new ApiError('Unsupported file', 'VALIDATION_ERROR', undefined, 400),
    )
    render(<ImportDataPanel />)
      const file = new File(['MZ'], 'tool.exe')
    fireEvent.change(screen.getByLabelText('File to import'), { target: { files: [file] } })
    await waitFor(() => expect(toastError).toHaveBeenCalledWith('This file cannot be imported'))
    expect(screen.getByRole('button', { name: 'Import' })).toBeDisabled()
  })

  it('falls back to its own words when the failure has no reason', async () => {
    vi.mocked(previewImport).mockRejectedValue(new Error('socket hang up'))
    render(<ImportDataPanel />)
    const file = new File(['zip'], 'export.zip')
    fireEvent.change(screen.getByLabelText('File to import'), { target: { files: [file] } })
    await waitFor(() => expect(toastError).toHaveBeenCalledWith('This file cannot be imported'))
  })
})
