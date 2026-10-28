import { fireEvent, render, screen, waitFor } from '@testing-library/react'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { ApiError } from '@/lib/api'
import * as questions from '@/lib/questions'
import type { Citation, QuestionEvent } from '@/lib/questions'
import * as assistant from '@/lib/assistant'
import type { Task } from '@/lib/assistant'
import { AnswerPanel } from './AnswerPanel'

vi.mock('@/lib/questions', async (importOriginal) => {
  const actual = await importOriginal<typeof import('@/lib/questions')>()
  return { ...actual, askDevotion: vi.fn() }
})
vi.mock('@/lib/api', async (importOriginal) => {
  const actual = await importOriginal<typeof import('@/lib/api')>()
  return { ...actual, addWidget: vi.fn() }
})
vi.mock('@/lib/assistant', async (importOriginal) => {
  const actual = await importOriginal<typeof import('@/lib/assistant')>()
  return { ...actual, startTask: vi.fn(), getTask: vi.fn() }
})
vi.mock('sonner', () => ({ toast: { success: vi.fn(), error: vi.fn() } }))

const ask = vi.mocked(questions.askDevotion)
const startTask = vi.mocked(assistant.startTask)

const RUNNING: Task = {
  id: 't1',
  request: 'Crée une page Courses',
  status: 'done',
  model: null,
  driver: 'model',
  plan: ['Créer la page'],
  steps: [],
  pending: null,
  errorCode: null,
  undoReport: null,
  attachments: [],
  canUndo: false,
  createdAt: '2026-10-01T10:00:00Z',
  updatedAt: '2026-10-01T10:00:00Z',
}
const A = '0f8fad5b-d9cb-469f-a165-70867728950e'
const invoice: Citation = { id: A, title: 'Facture EDF', kind: 'entry', databaseId: 'db' }

async function* frames(list: QuestionEvent[]): AsyncGenerator<QuestionEvent> {
  for (const ev of list) yield ev
}

function renderPanel(overrides: Partial<Parameters<typeof AnswerPanel>[0]> = {}) {
  const props = {
    open: true,
    onOpenChange: vi.fn(),
    model: {
      kind: 'ready' as const,
      model: { providerId: 'p', providerName: 'OpenRouter', modelId: 'm', label: 'M', capabilities: ['text' as const], egress: 'OpenRouter' },
    },
    dashboards: [],
    onOpenCitation: vi.fn(),
    onOpenSettings: vi.fn(),
    ...overrides,
  }
  render(<AnswerPanel {...props} />)
  return props
}

function typeAndAsk(text: string) {
  fireEvent.change(screen.getByRole('textbox', { name: 'Your question' }), { target: { value: text } })
  fireEvent.click(screen.getByRole('button', { name: 'Ask' }))
}

describe('AnswerPanel', () => {
  beforeEach(() => ask.mockReset())

  it('shows the streamed answer with its citation as a link that opens the entry', async () => {
    ask.mockReturnValue(
      frames([
        { type: 'step', tool: 'search' },
        { type: 'token', text: `Une facture est en retard : [[${A}]]` },
        { type: 'citation', citation: invoice },
        { type: 'done', stop: 'end_turn' },
      ]),
    )
    const props = renderPanel()
    expect(screen.getByText('Sends excerpts to: OpenRouter')).toBeInTheDocument()
    typeAndAsk('Quelles factures sont en retard ?')

    const link = await screen.findByRole('button', { name: 'Open Facture EDF' })
    expect(screen.getByText(/Une facture est en retard/)).toBeInTheDocument()
    expect(screen.queryByText(new RegExp(A))).not.toBeInTheDocument()
    fireEvent.click(link)
    expect(props.onOpenCitation).toHaveBeenCalledWith(invoice)
    expect(screen.getByRole('button', { name: 'Pin to a dashboard' })).toBeInTheDocument()
  })

  it('sends the earlier turns with a follow-up question', async () => {
    ask.mockReturnValueOnce(frames([{ type: 'token', text: 'Trois.' }, { type: 'done', stop: 'end_turn' }]))
    renderPanel()
    typeAndAsk('Combien de factures ?')
    await screen.findByText('Trois.')
    ask.mockReturnValueOnce(frames([{ type: 'done', stop: 'end_turn' }]))
    typeAndAsk('Et en retard ?')
    await waitFor(() => expect(ask).toHaveBeenCalledTimes(2))
    expect(ask.mock.calls[1][1]).toEqual([
      { role: 'user', text: 'Combien de factures ?' },
      { role: 'assistant', text: 'Trois.' },
    ])
  })

  it('without a model, says so and leads to Settings › Assistant', async () => {
    // The refusal comes before any frame, like the real stream's.
    // eslint-disable-next-line require-yield
    async function* refused(): AsyncGenerator<QuestionEvent> {
      throw new ApiError('no model', 'LLM_NOT_CONFIGURED', undefined, 400)
    }
    ask.mockImplementation(() => refused())
    const props = renderPanel({ model: { kind: 'unknown' } })
    typeAndAsk('Bonjour ?')
    fireEvent.click(await screen.findByRole('button', { name: 'Choose a model in Settings › Assistant' }))
    expect(props.onOpenSettings).toHaveBeenCalled()
  })

  it('stops a running answer and keeps what was written', async () => {
    let release: () => void = () => {}
    ask.mockImplementation((_q, _h, signal) =>
      (async function* () {
        yield { type: 'token', text: 'Je cherche' } as QuestionEvent
        await new Promise<void>((resolve) => {
          release = resolve
          signal?.addEventListener('abort', () => resolve())
        })
        if (signal?.aborted) throw new DOMException('aborted', 'AbortError')
      })(),
    )
    renderPanel()
    typeAndAsk('Longue question ?')
    await screen.findByText('Je cherche')
    fireEvent.click(screen.getByRole('button', { name: 'Stop' }))
    expect(await screen.findByText('Answer stopped.')).toBeInTheDocument()
    expect(screen.getByText('Je cherche')).toBeInTheDocument()
    release()
  })

  it('starts a task when the answer is a request for an action, and shows it', async () => {
    startTask.mockResolvedValue(RUNNING)
    ask.mockReturnValue(
      frames([
        { type: 'task', request: 'Crée une page Courses avec pain et lait' },
        { type: 'done', stop: 'task' },
      ]),
    )
    renderPanel()
    typeAndAsk('Fais-moi une page de courses')
    await waitFor(() => expect(startTask).toHaveBeenCalledWith('Crée une page Courses avec pain et lait', []))
    expect(await screen.findByRole('article', { name: 'Task' })).toHaveTextContent('Créer la page')
  })

  it('sends a request with a photo straight to a task', async () => {
    startTask.mockResolvedValue(RUNNING)
    const { container } = render(
      <AnswerPanel
        open
        onOpenChange={vi.fn()}
        model={{ kind: 'none' }}
        dashboards={[]}
        onOpenCitation={vi.fn()}
        onOpenSettings={vi.fn()}
      />,
    )
    const photo = new File(['x'], 'carnet.jpg', { type: 'image/jpeg' })
    const input = (container.ownerDocument.querySelector('input[type="file"]') as HTMLInputElement)
    fireEvent.change(input, { target: { files: [photo] } })
    expect(screen.getByRole('button', { name: 'Remove carnet.jpg' })).toBeInTheDocument()
    typeAndAsk('Range ces dépenses')
    await waitFor(() => expect(startTask).toHaveBeenCalledWith('Range ces dépenses', [photo]))
    expect(ask).not.toHaveBeenCalled()
  })
})
