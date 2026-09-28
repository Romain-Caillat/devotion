import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest'

const toastWarning = vi.fn()
vi.mock('sonner', () => ({ toast: { error: vi.fn(), warning: (...a: unknown[]) => toastWarning(...a) } }))

import {
  enqueue,
  flush,
  pendingOps,
  ProtectedValueError,
  startOutbox,
  stopOutbox,
  type OutboxOp,
} from './outbox'
import { memoryVault, type Vault } from './store'
import { listKept, resetKeptForTests, setKeptUser } from './kept'
import { resetConnectivityForTests } from './connectivity'

interface Call {
  method: string
  url: string
  body: Record<string, unknown> | undefined
}

type Answer = Response | 'network' | Promise<Response | 'network'>

let calls: Call[] = []
let answer: (call: Call) => Answer = () => ok({})

function ok(data: unknown, extra: Record<string, unknown> = {}, status = 200): Response {
  return new Response(JSON.stringify({ data, ...extra }), {
    status,
    headers: { 'content-type': 'application/json' },
  })
}

function refused(status: number, code: string): Response {
  return new Response(JSON.stringify({ error: { code, message: code } }), {
    status,
    headers: { 'content-type': 'application/json' },
  })
}

function deferred() {
  let resolve!: (r: Response) => void
  const promise = new Promise<Response>((r) => (resolve = r))
  return { promise, resolve }
}

let vault: Vault

beforeEach(async () => {
  calls = []
  answer = () => ok({})
  toastWarning.mockReset()
  resetKeptForTests()
  setKeptUser('u1')
  resetConnectivityForTests()
  vi.stubGlobal(
    'fetch',
    vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
      const url = String(input)
      if (url.endsWith('/api/health')) return new Response('ok', { status: 200 })
      const call: Call = {
        method: init?.method ?? 'GET',
        url: url.replace(/^\/api/, ''),
        body: typeof init?.body === 'string' ? JSON.parse(init.body) : undefined,
      }
      calls.push(call)
      const a = await answer(call)
      if (a === 'network') throw new TypeError('Failed to fetch')
      return a
    }),
  )
  vault = memoryVault()
  await startOutbox(vault)
})

afterEach(() => {
  stopOutbox()
  vi.useRealTimers()
  vi.unstubAllGlobals()
})

const stored = async () => (await vault.list<OutboxOp>('outbox')).map((s) => s.value)

describe('outbox order', () => {
  it('sends ops on one target in seq order, other targets in parallel', async () => {
    const first = deferred()
    answer = (c) => (c.url === '/blocks/a/values' && calls.filter((x) => x.url === c.url).length === 1 ? first.promise : ok({}))
    await enqueue({ kind: 'setCells', target: 'a', values: { n: 1 } })
    await enqueue({ kind: 'setTitle', target: 'a', title: 'T' })
    await enqueue({ kind: 'setCells', target: 'a', values: { n: 2 } })
    await enqueue({ kind: 'trash', target: 'b' })

    await vi.waitFor(() => expect(calls.map((c) => c.url)).toContain('/blocks/b'))
    // `a` still waits for its first answer: nothing else of `a` went out.
    expect(calls.filter((c) => c.url.startsWith('/blocks/a'))).toHaveLength(1)

    first.resolve(ok({}))
    await flush()
    expect(calls.filter((c) => c.url.startsWith('/blocks/a')).map((c) => [c.method, c.url, c.body])).toEqual([
      ['PATCH', '/blocks/a/values', { values: { n: 1 } }],
      ['PATCH', '/blocks/a', { properties: { title: 'T' } }],
      ['PATCH', '/blocks/a/values', { values: { n: 2 } }],
    ])
    expect(pendingOps()).toEqual([])
    expect(await stored()).toEqual([])
  })

  it('an op on a block created offline waits for its create', async () => {
    const create = deferred()
    answer = (c) => (c.url === '/blocks/pages' && calls.length === 1 ? create.promise : ok({}))
    const page = await enqueue({ kind: 'createPage' })
    const child = await enqueue({ kind: 'createPage', parent: page.target })
    await enqueue({ kind: 'setTitle', target: page.target, title: 'Hello', base: '' })
    expect(page.target).toMatch(/^[0-9a-f]{8}-[0-9a-f]{4}-7[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/)

    await vi.waitFor(() => expect(calls).toHaveLength(1))
    await new Promise((r) => setTimeout(r, 10))
    expect(calls).toHaveLength(1)

    create.resolve(ok({ id: page.target }, {}, 201))
    await flush()
    expect(calls.map((c) => [c.method, c.url, c.body])).toEqual([
      ['POST', '/blocks/pages', { id: page.target }],
      ['POST', '/blocks/pages', { id: child.target, parentId: page.target }],
      ['PATCH', `/blocks/${page.target}`, { properties: { title: 'Hello' }, base: { title: '' } }],
    ])
  })
})

describe('outbox coalescing', () => {
  it('a relation folded into an earlier op still waits for the new entry', async () => {
    vi.useFakeTimers()
    let n = 0
    answer = (c) => (c.url === '/blocks/a/values' && n++ === 0 ? 'network' : ok({}))
    await enqueue({ kind: 'setCells', target: 'a', values: { x: 1 } })
    await vi.advanceTimersByTimeAsync(0)
    const b = await enqueue({ kind: 'createEntry', parent: 'col' })
    const hold = deferred()
    const prev = answer
    answer = (c) => (c.method === 'POST' ? hold.promise : prev(c))
    const merged = await enqueue({ kind: 'setCells', target: 'a', values: { rel: [b.target] } })
    expect(merged.seq).toBeLessThan(b.seq)
    await vi.advanceTimersByTimeAsync(5_000)
    expect(calls.filter((c) => c.url === '/blocks/a/values')).toHaveLength(1)
    hold.resolve(ok({ id: b.target }, {}, 201))
    await vi.advanceTimersByTimeAsync(0)
    await flush()
    expect(calls.map((c) => c.url)).toEqual(['/blocks/a/values', '/blocks/col/entries', '/blocks/a/values'])
    expect(calls[2].body).toEqual({ values: { x: 1, rel: [b.target] } })
  })

  it('merges cell edits on one entry, keeping the earliest base per cell', async () => {
    const create = deferred()
    answer = (c) => (c.method === 'POST' ? create.promise : ok({}))
    const entry = await enqueue({ kind: 'createEntry', parent: 'col', title: 'Café' })
    await enqueue({ kind: 'setCells', target: entry.target, values: { a: 1 }, base: { a: null } })
    await enqueue({ kind: 'setCells', target: entry.target, values: { a: 2, b: 3 }, base: { a: 1, b: 0 } })
    await enqueue({ kind: 'setTitle', target: 'p', title: 'x' })
    expect(pendingOps().filter((o) => o.target === entry.target)).toHaveLength(2)

    create.resolve(ok({ id: entry.target }, {}, 201))
    await flush()
    expect(calls.filter((c) => c.url !== '/blocks/p').map((c) => [c.method, c.url, c.body])).toEqual([
      ['POST', '/blocks/col/entries', { id: entry.target, title: 'Café' }],
      ['PATCH', `/blocks/${entry.target}/values`, { values: { a: 2, b: 3 }, base: { a: null, b: 0 } }],
    ])
  })

  it('merges title edits, keeping the earliest base', async () => {
    const create = deferred()
    answer = (c) => (c.method === 'POST' ? create.promise : ok({}))
    const page = await enqueue({ kind: 'createPage' })
    await enqueue({ kind: 'setTitle', target: page.target, title: 'A', base: '' })
    await enqueue({ kind: 'setTitle', target: page.target, title: 'AB', base: 'A' })
    expect(pendingOps()).toHaveLength(2)
    create.resolve(ok({}, {}, 201))
    await flush()
    expect(calls[1].body).toEqual({ properties: { title: 'AB' }, base: { title: '' } })
  })

  it('never merges across another kind of op on the same target', async () => {
    const create = deferred()
    answer = (c) => (c.method === 'POST' ? create.promise : ok({}))
    const entry = await enqueue({ kind: 'createEntry', parent: 'col' })
    await enqueue({ kind: 'setCells', target: entry.target, values: { a: 1 } })
    await enqueue({ kind: 'setTitle', target: entry.target, title: 'T' })
    await enqueue({ kind: 'setCells', target: entry.target, values: { a: 2 } })
    expect(pendingOps()).toHaveLength(4)
  })
})

describe('outbox restart', () => {
  it('puts inflight ops back to pending and sends them in order', async () => {
    stopOutbox()
    const v = memoryVault()
    const op = (seq: number, state: OutboxOp['state'], title: string): OutboxOp => ({
      seq,
      opId: `op-${seq}`,
      at: new Date().toISOString(),
      kind: 'setTitle',
      target: 'p1',
      payload: { title },
      state,
    })
    await v.put('outbox', '9', op(9, 'inflight', 'nine'))
    await v.put('outbox', '10', op(10, 'pending', 'ten'))
    const hold = deferred()
    answer = () => hold.promise
    vault = v
    await startOutbox(v)
    await vi.waitFor(() => expect(calls).toHaveLength(1))
    expect(calls[0].body).toEqual({ properties: { title: 'nine' } })
    expect(pendingOps().map((o) => o.seq)).toEqual([9, 10])

    const next = await enqueue({ kind: 'trash', target: 'other' })
    expect(next.seq).toBe(11)
    hold.resolve(ok({}))
    await flush()
    // `hold` answered every request; ten went after nine.
    expect(calls.filter((c) => c.url === '/blocks/p1').map((c) => c.body)).toEqual([
      { properties: { title: 'nine' } },
      { properties: { title: 'ten' } },
    ])
    expect(await stored()).toEqual([])
  })

  it('a lost answer resent three times creates one entry with one id', async () => {
    vi.useFakeTimers()
    let lost = 0
    answer = (c) => {
      if (c.url === '/blocks/col/entries' && lost < 3) {
        lost++
        return 'network'
      }
      return ok({ id: c.body?.id }, {}, 201)
    }
    const op = await enqueue({ kind: 'createEntry', parent: 'col', title: 'Loyer' })
    await vi.advanceTimersByTimeAsync(20_000)
    await flush()
    const posts = calls.filter((c) => c.url === '/blocks/col/entries')
    expect(posts).toHaveLength(4)
    expect(new Set(posts.map((c) => c.body?.id))).toEqual(new Set([op.target]))
    expect(pendingOps()).toEqual([])
    expect(await stored()).toEqual([])
  })
})

describe('outbox refusals', () => {
  it('keeps a refused create and everything that depends on it', async () => {
    const create = deferred()
    answer = (c) => (c.url === '/blocks/col/entries' ? create.promise : ok({}))
    const entry = await enqueue({ kind: 'createEntry', parent: 'col', title: 'Loyer', values: { Montant: 800 }, label: 'Loyer' })
    await enqueue({ kind: 'setCells', target: entry.target, values: { Payé: true }, label: 'Loyer' })
    const sub = await enqueue({ kind: 'createPage', parent: entry.target })
    await enqueue({ kind: 'setTitle', target: sub.target, title: 'Notes' })
    await enqueue({ kind: 'setTitle', target: 'elsewhere', title: 'Fine' })

    create.resolve(refused(404, 'NOT_FOUND'))
    await flush()
    expect(calls.map((c) => c.url)).toEqual(['/blocks/col/entries', '/blocks/elsewhere'])
    expect(pendingOps()).toEqual([])
    expect(await stored()).toEqual([])
    const kept = listKept()
    expect(kept.every((k) => k.code === 'NOT_FOUND')).toBe(true)
    expect(kept.map((k) => [k.kind, k.target, k.cell ?? null, k.value]).sort()).toEqual(
      [
        ['title', entry.target, null, 'Loyer'],
        ['cell', entry.target, 'Montant', 800],
        ['cell', entry.target, 'Payé', true],
        ['title', sub.target, null, ''],
        ['title', sub.target, null, 'Notes'],
      ]
        // Same spot (title of `sub`): the later one replaces the earlier.
        .filter((r) => !(r[1] === sub.target && r[3] === ''))
        .sort(),
    )
    expect(toastWarning).toHaveBeenCalledTimes(1)
  })

  it('keeps a cell refused with a 400, with the server code', async () => {
    answer = () => refused(400, 'VALIDATION_ERROR_UNKNOWN_PROPERTY')
    await enqueue({ kind: 'setCells', target: 'e1', values: { Gone: 'x' }, label: 'Fiche' })
    await flush()
    expect(listKept()).toMatchObject([{ kind: 'cell', target: 'e1', cell: 'Gone', value: 'x', code: 'VALIDATION_ERROR_UNKNOWN_PROPERTY', title: 'Fiche' }])
    expect(await stored()).toEqual([])
  })

  it('never deletes an op whose kept version could not be written', async () => {
    resetKeptForTests() // no account: kept versions cannot be written
    answer = () => refused(404, 'NOT_FOUND')
    await enqueue({ kind: 'setCells', target: 'e1', values: { a: 1 } })
    await flush()
    expect((await stored()).map((o) => o.state)).toEqual(['kept'])
    expect(pendingOps()).toEqual([])

    setKeptUser('u1')
    await startOutbox(vault)
    expect(listKept()).toMatchObject([{ kind: 'cell', cell: 'a', value: 1, code: 'NOT_FOUND' }])
    expect(await stored()).toEqual([])
  })

  it('a trash of a block the server no longer finds is done', async () => {
    answer = () => refused(404, 'NOT_FOUND')
    await enqueue({ kind: 'trash', target: 'gone' })
    await flush()
    expect(listKept()).toEqual([])
    expect(await stored()).toEqual([])
  })

  it('retries a 5xx and a network failure with a backoff', async () => {
    vi.useFakeTimers()
    let n = 0
    answer = () => {
      n++
      if (n === 1) return refused(500, 'INTERNAL_ERROR')
      if (n === 2) return 'network'
      return ok({})
    }
    await enqueue({ kind: 'setCells', target: 'e1', values: { a: 1 } })
    await vi.advanceTimersByTimeAsync(0)
    expect(n).toBe(1)
    expect(pendingOps()).toHaveLength(1)
    await vi.advanceTimersByTimeAsync(999)
    expect(n).toBe(1)
    await vi.advanceTimersByTimeAsync(1)
    expect(n).toBe(2)
    await vi.advanceTimersByTimeAsync(2_000)
    await flush()
    expect(n).toBe(3)
    expect(pendingOps()).toEqual([])
    expect(listKept()).toEqual([])
  })
})

describe('outbox answers', () => {
  it('keeps the server value a cell edit overwrote, with one notice', async () => {
    answer = () =>
      ok({ id: 'e1' }, {
        superseded: [
          { cell: 'Montant', serverValue: 12 },
          { cell: 'Note', serverValue: 'old' },
        ],
      })
    await enqueue({ kind: 'setCells', target: 'e1', values: { Montant: 15, Note: 'new' }, base: { Montant: 10, Note: 'x' }, label: 'Courses' })
    await flush()
    expect(calls[0].body).toEqual({ values: { Montant: 15, Note: 'new' }, base: { Montant: 10, Note: 'x' } })
    expect(listKept().map((k) => [k.kind, k.cell, k.value, k.code]).sort()).toEqual([
      ['cell', 'Montant', 12, 'SUPERSEDED'],
      ['cell', 'Note', 'old', 'SUPERSEDED'],
    ])
    expect(toastWarning).toHaveBeenCalledTimes(1)
    expect(await stored()).toEqual([])
  })

  it('keeps an overwritten title as a title', async () => {
    answer = () => ok({ id: 'p1' }, { superseded: [{ cell: 'title', serverValue: 'Theirs' }] })
    await enqueue({ kind: 'setTitle', target: 'p1', title: 'Mine', base: 'Old' })
    await flush()
    expect(listKept()).toMatchObject([{ kind: 'title', target: 'p1', value: 'Theirs', code: 'SUPERSEDED' }])
  })
})

describe('outbox protected cells', () => {
  const envelope = { v: 1, level: 'secret', alg: 'A256GCM', kv: 1, iv: 'aa', ct: 'bb' }

  it('refuses a clear value for a protected column', () => {
    expect(() =>
      enqueue({ kind: 'setCells', target: 'e1', values: { Code: '1234' }, protectedColumns: ['Code'] }),
    ).toThrow(ProtectedValueError)
    expect(() =>
      enqueue({ kind: 'createEntry', parent: 'col', values: { Code: { preview: '12', redacted: true, v: 1, level: 'secret' } }, protectedColumns: ['Code'] }),
    ).toThrow(ProtectedValueError)
    expect(pendingOps()).toEqual([])
  })

  it('queues an envelope, or a cleared protected cell', async () => {
    const hold = deferred()
    answer = () => hold.promise
    await enqueue({ kind: 'setCells', target: 'e1', values: { Code: envelope }, protectedColumns: ['Code'] })
    await enqueue({ kind: 'setCells', target: 'e2', values: { Code: null, Other: 'clear' }, protectedColumns: ['Code'] })
    expect(pendingOps()).toHaveLength(2)
    hold.resolve(ok({}))
  })
})

describe('pending-changes counter', () => {
  it('lists queued ops next to the other unsent edits', async () => {
    const { listUnsentChanges, hasUnsentChanges } = await import('../unsentChanges')
    const hold = deferred()
    answer = () => hold.promise
    const entry = await enqueue({ kind: 'createEntry', parent: 'col' })
    await enqueue({ kind: 'setCells', target: entry.target, values: { a: 1, b: 2 } })
    await enqueue({ kind: 'setTitle', target: 'p1', title: 'T' })
    await enqueue({ kind: 'trash', target: 'p2' })
    await enqueue({ kind: 'createPage' })
    expect(listUnsentChanges().map((c) => [c.kind, c.cells ?? null])).toEqual([
      ['createEntry', null],
      ['setCells', ['a', 'b']],
      ['title', null],
      ['trash', null],
      ['createPage', null],
    ])
    expect(hasUnsentChanges()).toBe(true)
    hold.resolve(ok({}))
  })
})
