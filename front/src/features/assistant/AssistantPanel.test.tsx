import { fireEvent, render, screen, waitFor, within } from '@testing-library/react'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { ApiError } from '@/lib/api'
import * as llm from '@/lib/llm'
import type { AvailableModel, Provider, StreamEvent } from '@/lib/llm'
import { AssistantPanel } from './AssistantPanel'

vi.mock('@/lib/llm', async (importOriginal) => {
  const actual = await importOriginal<typeof import('@/lib/llm')>()
  return {
    ...actual,
    listAvailableModels: vi.fn(),
    getMyModels: vi.fn(),
    setMyModels: vi.fn(),
    listProviders: vi.fn(),
    createProvider: vi.fn(),
    updateProvider: vi.fn(),
    deleteProvider: vi.fn(),
    testProvider: vi.fn(),
    tryModel: vi.fn(),
  }
})
vi.mock('sonner', () => ({ toast: { success: vi.fn(), error: vi.fn() } }))

const api = vi.mocked(llm)

const MODELS: AvailableModel[] = [
  { providerId: 'p1', providerName: 'Ollama', modelId: 'llama3', label: 'Llama 3', capabilities: ['text'], egress: 'local' },
  {
    providerId: 'p2',
    providerName: 'OpenRouter',
    modelId: 'qwen/vl',
    label: 'Qwen VL',
    capabilities: ['text', 'vision'],
    egress: 'OpenRouter',
  },
]

const OPENROUTER: Provider = {
  id: 'p2',
  name: 'OpenRouter',
  kind: 'openai_compatible',
  baseUrl: 'https://openrouter.ai/api/v1',
  hasApiKey: true,
  apiKeyLast4: '4f2a',
  derivedEgress: 'OpenRouter',
  models: [
    { id: 'qwen/vl', label: 'Qwen VL', capabilities: ['text', 'vision'], egress: 'OpenRouter', egressOverride: null },
  ],
}

const notFound = () => new ApiError('Not found', 'NOT_FOUND', undefined, 404)

async function* events(list: StreamEvent[]): AsyncGenerator<StreamEvent> {
  for (const ev of list) yield ev
}

describe('AssistantPanel', () => {
  beforeEach(() => {
    for (const fn of Object.values(api)) if (vi.isMockFunction(fn)) fn.mockReset()
    api.listAvailableModels.mockResolvedValue(MODELS)
    api.getMyModels.mockResolvedValue({ questionsModel: null, documentsModel: null })
    api.listProviders.mockRejectedValue(notFound())
  })

  it('lets a member choose a model per use, each option saying where it sends excerpts', async () => {
    api.setMyModels.mockImplementation(async (patch) => ({ questionsModel: null, documentsModel: null, ...patch }))
    render(<AssistantPanel />)

    const questions = await screen.findByLabelText('Model for questions')
    expect(within(questions).getByRole('option', { name: 'None' })).toBeInTheDocument()
    expect(within(questions).getByRole('option', { name: 'Llama 3 — Stays at home' })).toBeInTheDocument()
    expect(within(questions).getByRole('option', { name: 'Qwen VL — Sends excerpts to: OpenRouter' })).toBeInTheDocument()
    // Members never see the providers.
    expect(screen.queryByText('Providers')).not.toBeInTheDocument()

    const option = within(questions).getByRole('option', { name: 'Qwen VL — Sends excerpts to: OpenRouter' })
    fireEvent.change(questions, { target: { value: (option as HTMLOptionElement).value } })
    await waitFor(() =>
      expect(api.setMyModels).toHaveBeenCalledWith({ questionsModel: { providerId: 'p2', modelId: 'qwen/vl' } }),
    )
    expect(await screen.findByText('Sends excerpts to: OpenRouter')).toBeInTheDocument()

    fireEvent.change(questions, { target: { value: '' } })
    await waitFor(() => expect(api.setMyModels).toHaveBeenLastCalledWith({ questionsModel: null }))
  })

  it('warns when the documents model cannot read images', async () => {
    api.getMyModels.mockResolvedValue({ questionsModel: null, documentsModel: { providerId: 'p1', modelId: 'llama3' } })
    render(<AssistantPanel />)
    expect(await screen.findByText(/does not read images/)).toBeInTheDocument()
  })

  it('says nothing is configured yet when there is no model', async () => {
    api.listAvailableModels.mockResolvedValue([])
    render(<AssistantPanel />)
    expect(await screen.findByText('The owner has not configured any model yet.')).toBeInTheDocument()
    expect(screen.queryByLabelText('Model for questions')).not.toBeInTheDocument()
  })

  it('streams the answer to a test question', async () => {
    api.getMyModels.mockResolvedValue({ questionsModel: { providerId: 'p1', modelId: 'llama3' }, documentsModel: null })
    api.tryModel.mockReturnValue(
      events([
        { type: 'model', model: { providerId: 'p1', modelId: 'llama3', label: 'Llama 3', capabilities: ['text'], egress: 'local' } },
        { type: 'token', text: 'Bon' },
        { type: 'token', text: 'jour' },
        { type: 'done', stop: 'end_turn' },
      ]),
    )
    render(<AssistantPanel />)
    fireEvent.change(await screen.findByLabelText('Test question'), { target: { value: 'Dis bonjour' } })
    fireEvent.click(screen.getByRole('button', { name: 'Send' }))
    expect(await screen.findByLabelText("The model's answer")).toHaveTextContent('Bonjour')
    expect(api.tryModel).toHaveBeenCalledWith('questions', 'Dis bonjour', expect.any(AbortSignal))
    expect(screen.getByText('Llama 3 — Stays at home', { selector: 'p' })).toBeInTheDocument()
  })

  it('shows a failed answer by its code', async () => {
    api.getMyModels.mockResolvedValue({ questionsModel: { providerId: 'p1', modelId: 'llama3' }, documentsModel: null })
    api.tryModel.mockReturnValue(events([{ type: 'error', code: 'LLM_UNREACHABLE' }]))
    render(<AssistantPanel />)
    fireEvent.change(await screen.findByLabelText('Test question'), { target: { value: '?' } })
    fireEvent.click(screen.getByRole('button', { name: 'Send' }))
    expect(await screen.findByRole('alert')).toHaveTextContent('The provider cannot be reached.')
  })

  it('shows the owner their providers with the key as its last characters only', async () => {
    api.listProviders.mockResolvedValue([OPENROUTER])
    api.updateProvider.mockResolvedValue(OPENROUTER)
    render(<AssistantPanel />)

    expect(await screen.findByText('Providers')).toBeInTheDocument()
    expect(screen.getByText(/OpenAI-compatible · 1 model · •••• ends with 4f2a/)).toBeInTheDocument()

    fireEvent.click(screen.getByRole('button', { name: 'Edit' }))
    const form = screen.getByRole('form', { name: 'Edit OpenRouter' })
    const key = within(form).getByLabelText('Access key')
    expect(key).toHaveValue('')
    expect(key).toHaveAttribute('placeholder', '•••• ends with 4f2a — leave empty to keep it')
    fireEvent.change(within(form).getByLabelText('Name'), { target: { value: 'OR' } })
    fireEvent.click(within(form).getByRole('button', { name: 'Save' }))
    await waitFor(() => expect(api.updateProvider).toHaveBeenCalled())
    const [id, patch] = api.updateProvider.mock.calls[0]
    expect(id).toBe('p2')
    // Saving without typing a key keeps it: no key field is sent.
    expect(patch).not.toHaveProperty('apiKey')
    expect(patch).toMatchObject({ name: 'OR', models: [{ id: 'qwen/vl', label: 'Qwen VL', capabilities: ['text', 'vision'] }] })
  })

  it('adds a provider with its key and models', async () => {
    api.listProviders.mockResolvedValue([])
    api.createProvider.mockResolvedValue({ ...OPENROUTER, id: 'p3', name: 'Ollama' })
    render(<AssistantPanel />)

    fireEvent.click(await screen.findByRole('button', { name: 'Add a provider' }))
    const form = screen.getByRole('form', { name: 'New provider' })
    fireEvent.change(within(form).getByLabelText('Name'), { target: { value: 'Ollama' } })
    fireEvent.change(within(form).getByLabelText('Address'), { target: { value: 'http://localhost:11434/v1' } })
    fireEvent.change(within(form).getByLabelText('Access key'), { target: { value: 'sk-local-123456789' } })
    fireEvent.click(within(form).getByRole('button', { name: 'Add a model' }))
    fireEvent.change(within(form).getByLabelText('Identifier'), { target: { value: 'llava' } })
    fireEvent.click(within(form).getByLabelText('Images'))
    fireEvent.click(within(form).getByRole('button', { name: 'Save' }))

    await waitFor(() =>
      expect(api.createProvider).toHaveBeenCalledWith({
        name: 'Ollama',
        kind: 'openai_compatible',
        baseUrl: 'http://localhost:11434/v1',
        apiKey: 'sk-local-123456789',
        models: [{ id: 'llava', capabilities: ['text', 'vision'] }],
      }),
    )
  })
})
