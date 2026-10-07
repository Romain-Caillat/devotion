import { apiRequest, apiStream } from './api'

/**
 * intelligence/configure-models — the client side of the shared model
 * engine: the models anyone may choose, the person's own choice, the
 * owner's providers, and a reader for streamed answers that the
 * questions and document features reuse.
 *
 * Streamed answers are server-sent events on a POST (fetch stream, not
 * EventSource: the session token rides in a header). Frames, in order:
 * `model` → `token`* / `tool_call`* → `done` | `error`.
 */

export type Capability = 'text' | 'vision'
export type Purpose = 'questions' | 'documents'
export type ProviderKind = 'openai_compatible' | 'anthropic'

/** `'local'` when nothing leaves the household, else who receives excerpts. */
export type Egress = string
export const LOCAL_EGRESS = 'local'

export interface AvailableModel {
  providerId: string
  providerName: string
  modelId: string
  label: string
  capabilities: Capability[]
  egress: Egress
}

export interface ModelRef {
  providerId: string
  modelId: string
}

export interface MyModels {
  questionsModel: ModelRef | null
  documentsModel: ModelRef | null
}

/** What a provider charges, in euros per million tokens. */
export interface ModelPrice {
  input: number
  output: number
  /** Input read from the provider's cache; absent: the input price. */
  cacheRead?: number
  /** Input written to the provider's cache; absent: 1.25 × input. */
  cacheWrite?: number
}

export interface ProviderModel {
  id: string
  label: string
  capabilities: Capability[]
  /** Effective label: the owner's override, else derived from the address. */
  egress: Egress
  egressOverride: string | null
  price: ModelPrice | null
  /** Remote and unpriced: nobody can choose or use it. */
  needsPrice: boolean
}

/** A provider as its owner sees it. The key itself never comes back. */
export interface Provider {
  id: string
  name: string
  kind: ProviderKind
  baseUrl: string
  hasApiKey: boolean
  apiKeyLast4: string | null
  derivedEgress: Egress
  models: ProviderModel[]
}

export interface ProviderModelInput {
  id: string
  label?: string
  capabilities: Capability[]
  egress?: string
  price?: ModelPrice
}

export interface ProviderInput {
  name: string
  kind: ProviderKind
  baseUrl: string
  /** Create: optional. Update: absent keeps, `null` removes, a string replaces. */
  apiKey?: string | null
  models: ProviderModelInput[]
}

export interface ProviderTest {
  ok: boolean
  code: string | null
}

export function sameModel(a: ModelRef | null | undefined, b: ModelRef | null | undefined): boolean {
  return !!a && !!b && a.providerId === b.providerId && a.modelId === b.modelId
}

export function listAvailableModels(): Promise<AvailableModel[]> {
  return apiRequest<AvailableModel[]>('/llm/models')
}

export function getMyModels(): Promise<MyModels> {
  return apiRequest<MyModels>('/me/models')
}

/** Only the fields given change; `null` means "no model". */
export function setMyModels(patch: Partial<MyModels>): Promise<MyModels> {
  return apiRequest<MyModels>('/me/models', { method: 'PUT', body: { ...patch } })
}

/** Owner only: anyone else gets a 404 (the list does not exist for them). */
export function listProviders(): Promise<Provider[]> {
  return apiRequest<Provider[]>('/llm/providers')
}

export function createProvider(input: ProviderInput): Promise<Provider> {
  return apiRequest<Provider>('/llm/providers', { method: 'POST', body: { ...input } })
}

export function updateProvider(id: string, patch: Partial<ProviderInput>): Promise<Provider> {
  return apiRequest<Provider>(`/llm/providers/${id}`, { method: 'PATCH', body: { ...patch } })
}

export function deleteProvider(id: string): Promise<void> {
  return apiRequest<void>(`/llm/providers/${id}`, { method: 'DELETE' })
}

export function testProvider(id: string): Promise<ProviderTest> {
  return apiRequest<ProviderTest>(`/llm/providers/${id}/test`, { method: 'POST' })
}

/**
 * intelligence/cap-model-spending — amounts are micro-euros (integers),
 * shown with `microsToEuros` + `formatCurrency`.
 */
export interface HouseholdSpending {
  capMicros: number
  monthTotalMicros: number
  capReached: boolean
  /** Paid calls whose provider reported no consumption (counted 0). */
  unreportedCalls: number
  /** Input tokens of the month's paid calls, and the part read from cache. */
  monthInputTokens: number
  monthCacheReadTokens: number
  byPerson: { userId: string | null; email: string | null; monthTotalMicros: number }[]
}

export interface MySpending {
  monthTotalMicros: number
  capReached: boolean
}

export function microsToEuros(micros: number): number {
  return micros / 1_000_000
}

/** Owner only (404 for anyone else). */
export function getHouseholdSpending(): Promise<HouseholdSpending> {
  return apiRequest<HouseholdSpending>('/llm/spending')
}

export function setSpendingCap(monthlyCapEuros: number): Promise<HouseholdSpending> {
  return apiRequest<HouseholdSpending>('/llm/spending', { method: 'PUT', body: { monthlyCapEuros } })
}

export function getMySpending(): Promise<MySpending> {
  return apiRequest<MySpending>('/me/spending')
}

/** The model an answer comes from, sent first. */
export interface StreamModel {
  providerId: string
  modelId: string
  label: string
  capabilities: Capability[]
  egress: Egress
}

export type StreamEvent =
  | { type: 'model'; model: StreamModel }
  | { type: 'token'; text: string }
  | { type: 'toolCall'; id: string; name: string; arguments: unknown }
  | { type: 'done'; stop: string }
  | { type: 'error'; code: string }
  /** A frame this client does not know (a later lot's): passed through. */
  | { type: 'other'; event: string; data: unknown }

function toEvent(event: string, data: unknown): StreamEvent {
  const d = (data ?? {}) as Record<string, unknown>
  switch (event) {
    case 'model':
      return { type: 'model', model: d as unknown as StreamModel }
    case 'token':
      return { type: 'token', text: typeof d.text === 'string' ? d.text : '' }
    case 'tool_call':
      return { type: 'toolCall', id: String(d.id ?? ''), name: String(d.name ?? ''), arguments: d.arguments }
    case 'done':
      return { type: 'done', stop: String(d.stop ?? '') }
    case 'error':
      return { type: 'error', code: typeof d.code === 'string' ? d.code : 'LLM_PROVIDER_ERROR' }
    default:
      return { type: 'other', event, data }
  }
}

/**
 * Split SSE text into complete frames. Returns the frames and the
 * unfinished remainder to prepend to the next chunk.
 */
export function parseSseChunk(buffer: string): { events: StreamEvent[]; rest: string } {
  const events: StreamEvent[] = []
  const normalized = buffer.replace(/\r\n/g, '\n')
  const blocks = normalized.split('\n\n')
  const rest = blocks.pop() ?? ''
  for (const block of blocks) {
    let event = 'message'
    const data: string[] = []
    for (const line of block.split('\n')) {
      if (line.startsWith(':')) continue
      const colon = line.indexOf(':')
      const field = colon === -1 ? line : line.slice(0, colon)
      const value = colon === -1 ? '' : line.slice(colon + 1).replace(/^ /, '')
      if (field === 'event') event = value
      else if (field === 'data') data.push(value)
    }
    if (data.length === 0) continue
    let parsed: unknown = null
    try {
      parsed = JSON.parse(data.join('\n'))
    } catch {
      parsed = data.join('\n')
    }
    events.push(toEvent(event, parsed))
  }
  return { events, rest }
}

/**
 * POST `body` to a streaming route and yield its frames as they arrive.
 * Stops after `done` or `error`. Aborting `signal` stops the answer
 * (the server drops the model call with it). A refusal before the
 * stream (no model chosen: `LLM_NOT_CONFIGURED`) throws an `ApiError`.
 * A stream cut without `done` ends with an `error` frame
 * (`LLM_PROVIDER_ERROR`).
 */
export async function* streamModelAnswer(
  url: string,
  body: Record<string, unknown>,
  signal?: AbortSignal,
): AsyncGenerator<StreamEvent> {
  const response = await apiStream(url, { method: 'POST', body, signal })
  const reader = response.body?.getReader()
  if (!reader) {
    yield { type: 'error', code: 'LLM_PROVIDER_ERROR' }
    return
  }
  const decoder = new TextDecoder()
  let buffer = ''
  try {
    for (;;) {
      const { done, value } = await reader.read()
      buffer += done ? decoder.decode() + '\n\n' : decoder.decode(value, { stream: true })
      const { events, rest } = parseSseChunk(buffer)
      buffer = rest
      for (const ev of events) {
        yield ev
        if (ev.type === 'done' || ev.type === 'error') return
      }
      if (done) {
        yield { type: 'error', code: 'LLM_PROVIDER_ERROR' }
        return
      }
    }
  } finally {
    reader.cancel().catch(() => {})
  }
}

/** A test question to the person's own model, with none of their data. */
export function tryModel(purpose: Purpose, prompt: string, signal?: AbortSignal): AsyncGenerator<StreamEvent> {
  return streamModelAnswer('/llm/try', { purpose, prompt }, signal)
}
