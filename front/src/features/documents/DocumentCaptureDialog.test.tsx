import { act, fireEvent, render, screen, waitFor } from '@testing-library/react'
import { MemoryRouter } from 'react-router'
import { toast } from 'sonner'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import * as llm from '@/lib/llm'
import * as documents from '@/lib/documents'
import type { DocumentReading, OfferedDatabase, ReceivedDocument } from '@/lib/documents'
import type { Block } from '@/lib/types'
import { DocumentCaptureDialog } from './DocumentCaptureDialog'
import { DROP_DATABASE_ATTR, closeDocumentCapture, installDocumentDrop, openDocumentCapture } from './captureStore'

vi.mock('@/lib/llm', async (importOriginal) => ({
  ...(await importOriginal<typeof import('@/lib/llm')>()),
  listAvailableModels: vi.fn(),
  getMyModels: vi.fn(),
}))
vi.mock('@/lib/documents', async (importOriginal) => ({
  ...(await importOriginal<typeof import('@/lib/documents')>()),
  sendDocument: vi.fn(),
  readDocument: vi.fn(),
  confirmDocument: vi.fn(),
}))
vi.mock('sonner', () => ({ toast: { success: vi.fn(), error: vi.fn() } }))

const models = vi.mocked(llm)
const docs = vi.mocked(documents)

const INVOICES: OfferedDatabase = {
  id: 'db-1',
  name: 'Invoices',
  autoCreate: false,
  columns: [
    { name: 'Amount', type: 'number' },
    { name: 'Category', type: 'select', options: ['Energy', 'Phone'] },
  ],
}
const NOTES: OfferedDatabase = { id: 'db-2', name: 'Notes', autoCreate: false, columns: [{ name: 'Amount', type: 'text' }] }

const RECEIVED: ReceivedDocument = {
  captureId: 'cap-1',
  file: { id: 'f-1', filename: 'bill.png', mimeType: 'image/png', signedUrl: '/api/files/f-1?exp=1&sig=x' },
  model: { providerId: 'p', modelId: 'm', label: 'Qwen VL', capabilities: ['text', 'vision'], egress: 'OpenRouter' },
}

function reading(entry: Block | null = null): DocumentReading {
  return {
    proposal: {
      databaseId: 'db-1',
      databaseConfidence: 'sure',
      title: 'EDF March',
      titleConfidence: 'sure',
      values: { Amount: 84.2 },
      confidence: { Amount: 'sure', Category: 'unsure' },
      summary: 'EDF invoice',
      reason: 'An energy bill',
    },
    databases: [INVOICES, NOTES],
    model: RECEIVED.model,
    entry,
  }
}

const ENTRY = { id: 'e-1', type: 'page', parentId: 'db-1', properties: {} } as unknown as Block

function withModel(chosen: boolean) {
  models.listAvailableModels.mockResolvedValue([
    { providerId: 'p', providerName: 'OpenRouter', modelId: 'm', label: 'Qwen VL', capabilities: ['text', 'vision'], egress: 'OpenRouter' },
  ])
  models.getMyModels.mockResolvedValue({
    questionsModel: null,
    documentsModel: chosen ? { providerId: 'p', modelId: 'm' } : null,
  })
}

function mount() {
  return render(
    <MemoryRouter>
      <DocumentCaptureDialog />
    </MemoryRouter>,
  )
}

function pickFile() {
  const input = screen.getByTestId('document-file-input') as HTMLInputElement
  const file = new File([new Uint8Array([1, 2, 3])], 'bill.png', { type: 'image/png' })
  fireEvent.change(input, { target: { files: [file] } })
}

describe('DocumentCaptureDialog (capture/photograph-documents)', () => {
  beforeEach(() => {
    vi.clearAllMocks()
  })
  afterEach(() => {
    act(() => closeDocumentCapture())
  })

  it('says where the document goes before anything is sent', async () => {
    withModel(true)
    mount()
    act(() => openDocumentCapture())
    expect(await screen.findByText(/Read by Qwen VL · Sends excerpts to: OpenRouter/)).toBeInTheDocument()
    expect(docs.sendDocument).not.toHaveBeenCalled()
  })

  it('offers no sending without a documents model, and points to the settings', async () => {
    withModel(false)
    mount()
    act(() => openDocumentCapture())
    expect(await screen.findByText(/No model is chosen to read documents/)).toBeInTheDocument()
    expect(screen.getByRole('button', { name: /Choose a file/ })).toBeDisabled()
    expect(screen.getByRole('button', { name: /Choose a model in Settings/ })).toBeInTheDocument()
  })

  it('marks what to check, and confirms the corrected entry', async () => {
    withModel(true)
    docs.sendDocument.mockResolvedValue(RECEIVED)
    docs.readDocument.mockResolvedValue(reading())
    docs.confirmDocument.mockResolvedValue(ENTRY)
    mount()
    act(() => openDocumentCapture())
    await waitFor(() => expect(screen.getByRole('button', { name: /Choose a file/ })).toBeEnabled())
    pickFile()

    const category = await screen.findByLabelText(/Category/)
    // Only the field the model was unsure of carries the mark.
    expect(screen.getAllByText('to check')).toHaveLength(1)
    expect(category.closest('div')?.textContent).toContain('to check')
    expect(screen.getByLabelText(/Amount/)).toHaveValue(84.2)
    fireEvent.change(category, { target: { value: 'Energy' } })
    fireEvent.click(screen.getByRole('button', { name: 'Confirm' }))

    await waitFor(() => expect(docs.confirmDocument).toHaveBeenCalled())
    const [captureId, input] = docs.confirmDocument.mock.calls[0]
    expect(captureId).toBe('cap-1')
    expect(input).toMatchObject({ databaseId: 'db-1', title: 'EDF March', values: { Amount: 84.2, Category: 'Energy' } })
    expect(toast.success).toHaveBeenCalledWith('Entry created in Invoices', expect.anything())
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull())
  })

  it('keeps matching values when the person switches database', async () => {
    withModel(true)
    docs.sendDocument.mockResolvedValue(RECEIVED)
    docs.readDocument.mockResolvedValue(reading())
    docs.confirmDocument.mockResolvedValue(ENTRY)
    mount()
    act(() => openDocumentCapture())
    await waitFor(() => expect(screen.getByRole('button', { name: /Choose a file/ })).toBeEnabled())
    pickFile()
    fireEvent.change(await screen.findByLabelText(/Database/), { target: { value: 'db-2' } })
    expect(screen.queryByLabelText(/Category/)).toBeNull()
    fireEvent.click(screen.getByRole('button', { name: 'Confirm' }))
    await waitFor(() => expect(docs.confirmDocument).toHaveBeenCalled())
    expect(docs.confirmDocument.mock.calls[0][1]).toMatchObject({ databaseId: 'db-2', values: { Amount: '84.2' } })
  })

  it('closes with a notice when the database filed the document alone', async () => {
    withModel(true)
    docs.sendDocument.mockResolvedValue(RECEIVED)
    docs.readDocument.mockResolvedValue(reading(ENTRY))
    mount()
    act(() => openDocumentCapture())
    await waitFor(() => expect(screen.getByRole('button', { name: /Choose a file/ })).toBeEnabled())
    pickFile()
    await waitFor(() => expect(toast.success).toHaveBeenCalledWith('Document filed on its own in Invoices', expect.anything()))
    expect(screen.queryByRole('button', { name: 'Confirm' })).toBeNull()
    expect(docs.confirmDocument).not.toHaveBeenCalled()
  })

  it('asks before sending a dropped file', async () => {
    withModel(true)
    docs.sendDocument.mockResolvedValue(RECEIVED)
    docs.readDocument.mockResolvedValue(reading())
    mount()
    const file = new File([new Uint8Array([1])], 'scan.pdf', { type: 'application/pdf' })
    act(() => openDocumentCapture({ file }))
    expect(await screen.findByText(/Send “scan.pdf” to the model/)).toBeInTheDocument()
    expect(docs.sendDocument).not.toHaveBeenCalled()
    await waitFor(() => expect(screen.getByRole('button', { name: 'Send' })).toBeEnabled())
    fireEvent.click(screen.getByRole('button', { name: 'Send' }))
    await waitFor(() => expect(docs.sendDocument).toHaveBeenCalledWith(file, expect.anything()))
  })
})

describe('dropping a file on the app', () => {
  function drop(target: Element, file: File) {
    const ev = new Event('drop', { bubbles: true, cancelable: true }) as DragEvent
    Object.defineProperty(ev, 'dataTransfer', { value: { types: ['Files'], files: [file] } })
    act(() => {
      target.dispatchEvent(ev)
    })
    return ev
  }

  afterEach(() => {
    act(() => closeDocumentCapture())
    document.body.querySelectorAll('[data-test-page]').forEach((n) => n.remove())
  })

  it('leaves a drop inside an editor to the editor', () => {
    const uninstall = installDocumentDrop(window)
    const editor = document.createElement('div')
    editor.setAttribute('contenteditable', 'true')
    editor.setAttribute('data-test-page', '')
    document.body.append(editor)
    expect(drop(editor, new File(['x'], 'a.png')).defaultPrevented).toBe(false)
    uninstall()
  })

  it('prefers the database it lands on when the model hesitates', async () => {
    withModel(true)
    const other: OfferedDatabase = { id: 'db-9', name: 'Receipts', autoCreate: false, columns: [] }
    const hesitant = reading()
    hesitant.proposal.databaseConfidence = 'unsure'
    hesitant.databases = [INVOICES, other]
    docs.sendDocument.mockResolvedValue(RECEIVED)
    docs.readDocument.mockResolvedValue(hesitant)
    mount()
    const page = document.createElement('div')
    page.setAttribute(DROP_DATABASE_ATTR, 'db-9')
    page.setAttribute('data-test-page', '')
    const inner = document.createElement('div')
    page.append(inner)
    document.body.append(page)
    expect(drop(inner, new File(['x'], 'ticket.png')).defaultPrevented).toBe(true)
    await waitFor(() => expect(screen.getByRole('button', { name: 'Send' })).toBeEnabled())
    fireEvent.click(screen.getByRole('button', { name: 'Send' }))
    expect(await screen.findByLabelText(/Database/)).toHaveValue('db-9')
  })
})
