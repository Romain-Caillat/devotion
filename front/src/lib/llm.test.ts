import { describe, expect, it, vi } from 'vitest'
import { apiStream } from './api'
import { parseSseChunk, streamModelAnswer, type StreamEvent } from './llm'

vi.mock('./api', () => ({ apiRequest: vi.fn(), apiStream: vi.fn() }))

function sse(chunks: string[]): Response {
  const encoder = new TextEncoder()
  const body = new ReadableStream<Uint8Array>({
    start(controller) {
      for (const c of chunks) controller.enqueue(encoder.encode(c))
      controller.close()
    },
  })
  return new Response(body, { headers: { 'Content-Type': 'text/event-stream' } })
}

async function collect(gen: AsyncGenerator<StreamEvent>): Promise<StreamEvent[]> {
  const out: StreamEvent[] = []
  for await (const ev of gen) out.push(ev)
  return out
}

describe('streamed model answers', () => {
  it('keeps an unfinished frame for the next chunk', () => {
    const { events, rest } = parseSseChunk('event: token\ndata: {"text":"a"}\n\nevent: tok')
    expect(events).toEqual([{ type: 'token', text: 'a' }])
    expect(rest).toBe('event: tok')
  })

  it('reads frames split anywhere, in order, and stops at done', async () => {
    vi.mocked(apiStream).mockResolvedValue(
      sse([
        'event: model\ndata: {"providerId":"p","modelId":"m","label":"M","capabilities":["text"],"egress":"local"}\n\nevent: to',
        'ken\ndata: {"text":"Bon"}\n\nevent: token\ndata: {"text":"jour"}\n\n',
        ': keep-alive\n\nevent: tool_call\ndata: {"id":"c1","name":"search","arguments":{"q":"x"}}\n\n',
        'event: done\ndata: {"stop":"end_turn"}\n\nevent: token\ndata: {"text":"ignored"}\n\n',
      ]),
    )
    const out = await collect(streamModelAnswer('/llm/try', { purpose: 'questions', prompt: 'x' }))
    expect(out.map((e) => e.type)).toEqual(['model', 'token', 'token', 'toolCall', 'done'])
    expect(out[2]).toEqual({ type: 'token', text: 'jour' })
    expect(out[3]).toEqual({ type: 'toolCall', id: 'c1', name: 'search', arguments: { q: 'x' } })
  })

  it('ends a stream cut before done with an error', async () => {
    vi.mocked(apiStream).mockResolvedValue(sse(['event: token\ndata: {"text":"Bon"}\n\n']))
    const out = await collect(streamModelAnswer('/llm/try', {}))
    expect(out).toEqual([
      { type: 'token', text: 'Bon' },
      { type: 'error', code: 'LLM_PROVIDER_ERROR' },
    ])
  })
})
