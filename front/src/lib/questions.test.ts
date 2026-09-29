import { describe, expect, it, vi } from 'vitest'
import { apiStream } from './api'
import { answerParts, askDevotion, type Citation, type QuestionEvent } from './questions'

vi.mock('./api', () => ({ apiRequest: vi.fn(), apiStream: vi.fn() }))

const A = '0f8fad5b-d9cb-469f-a165-70867728950e'
const B = '7c9e6679-7425-40de-944b-e07fc1f90ae7'
const entry: Citation = { id: A, title: 'Facture EDF', kind: 'entry', databaseId: B }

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

describe('answerParts', () => {
  it('turns a cited marker into a link and drops a marker nothing returned', () => {
    const parts = answerParts(`En retard : [[${A}]] et [[${B}]].`, [entry])
    expect(parts).toEqual([
      { type: 'text', text: 'En retard : ' },
      { type: 'cite', citation: entry },
      { type: 'text', text: ' et ' },
      { type: 'text', text: '.' },
    ])
  })

  it('hides a marker still being written while the answer streams', () => {
    const parts = answerParts(`Voici [[0f8fad5b-d9cb`, [], true)
    expect(parts).toEqual([{ type: 'text', text: 'Voici ' }])
  })
})

describe('askDevotion', () => {
  it('sends a follow-up after a very long answer, cut to the kept length', async () => {
    vi.mocked(apiStream).mockResolvedValue(sse(['event: done\ndata: {"stop":"end_turn"}\n\n']))
    const long = 'é'.repeat(9000)
    const history = Array.from({ length: 14 }, (_, i) => ({
      role: i % 2 === 0 ? ('user' as const) : ('assistant' as const),
      text: long,
    }))
    for await (const ev of askDevotion('Et ensuite ?', history)) void ev
    const body = vi.mocked(apiStream).mock.calls.at(-1)![1]!.body as { history: { text: string }[] }
    expect(body.history).toHaveLength(10)
    for (const turn of body.history) expect(turn.text).toHaveLength(4000)
  })

  it('reads steps and citations, then stops at done', async () => {
    vi.mocked(apiStream).mockResolvedValue(
      sse([
        'event: model\ndata: {"providerId":"p","modelId":"m","label":"M","capabilities":["text"],"egress":"local"}\n\n',
        'event: step\ndata: {"tool":"search"}\n\nevent: token\ndata: {"text":"Oui"}\n\n',
        `event: citation\ndata: {"id":"${A}","title":"Facture EDF","kind":"entry","databaseId":"${B}"}\n\n`,
        'event: citation\ndata: {"id":"bad","kind":"weird"}\n\n',
        'event: done\ndata: {"stop":"end_turn"}\n\n',
      ]),
    )
    const out: QuestionEvent[] = []
    for await (const ev of askDevotion('Q ?', [{ role: 'user', text: 'avant' }])) out.push(ev)
    expect(out.map((e) => e.type)).toEqual(['model', 'step', 'token', 'citation', 'done'])
    expect(out[3]).toEqual({ type: 'citation', citation: entry })
    expect(vi.mocked(apiStream).mock.calls.at(-1)![1]).toMatchObject({
      method: 'POST',
      body: { question: 'Q ?', history: [{ role: 'user', text: 'avant' }] },
    })
  })
})
