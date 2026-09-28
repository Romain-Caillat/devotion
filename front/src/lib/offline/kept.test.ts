import { describe, it, expect, vi, beforeEach } from 'vitest'

const mockWarning = vi.fn()
vi.mock('sonner', () => ({ toast: { warning: (...a: unknown[]) => mockWarning(...a) } }))

import {
  KEPT_LIFETIME_MS,
  addKept,
  hydrateKept,
  keepRefusedCell,
  keptText,
  listKept,
  removeKept,
  resetKeptForTests,
  setKeptUser,
  subscribeKept,
} from './kept'
import { memoryVault } from './store'

const cell = { entryId: 'e1', entryTitle: 'Loyer', column: 'Montant', value: 820 }

describe('kept versions', () => {
  beforeEach(() => {
    localStorage.clear()
    mockWarning.mockReset()
    resetKeptForTests()
    setKeptUser('user-1')
  })

  it('are kept per account', () => {
    addKept({ kind: 'title', target: 'p1', title: 'A', value: 'mine', code: 'NOT_FOUND' })
    setKeptUser('user-2')
    expect(listKept()).toEqual([])
    setKeptUser('user-1')
    expect(listKept()).toHaveLength(1)
  })

  it('expire after 30 days, and are dropped from storage then', async () => {
    const vault = memoryVault()
    await hydrateKept('user-1', vault)
    const now = Date.now()
    addKept({ kind: 'title', target: 'old', title: '', value: 'x', code: 'NOT_FOUND', at: now - KEPT_LIFETIME_MS - 1 })
    addKept({ kind: 'title', target: 'new', title: '', value: 'y', code: 'NOT_FOUND', at: now - 1000 })
    expect(listKept(now).map((v) => v.target)).toEqual(['new'])
    await Promise.resolve()
    expect(await vault.list('kept')).toHaveLength(1)
  })

  it('a later refusal on the same cell replaces the earlier one', () => {
    addKept({ kind: 'cell', target: 'e1', cell: 'Montant', title: '', value: 1, code: 'NOT_FOUND' })
    addKept({ kind: 'cell', target: 'e1', cell: 'Note', title: '', value: 'n', code: 'NOT_FOUND' })
    addKept({ kind: 'cell', target: 'e1', cell: 'Montant', title: '', value: 2, code: 'NOT_FOUND' })
    expect(listKept().map((v) => `${v.cell}=${String(v.value)}`).sort()).toEqual(['Montant=2', 'Note=n'])
  })

  it('abandoning one removes it and tells listeners', () => {
    const listener = vi.fn()
    subscribeKept(listener)
    const v = addKept({ kind: 'title', target: 'p1', title: '', value: 'x', code: 'NOT_FOUND' })!
    removeKept(v.id)
    expect(listKept()).toEqual([])
    expect(listener).toHaveBeenCalledTimes(2)
  })

  it('nothing is kept without a signed-in account', () => {
    setKeptUser(null)
    expect(addKept({ kind: 'title', target: 'p1', title: '', value: 'x', code: 'NOT_FOUND' })).toBeNull()
  })

  it('a cell refused for good is kept, with a notification', () => {
    const err = Object.assign(new Error('gone'), { status: 404, code: 'NOT_FOUND' })
    expect(keepRefusedCell(err, cell)).toBe(true)
    expect(listKept()).toMatchObject([{ kind: 'cell', target: 'e1', cell: 'Montant', value: 820, code: 'NOT_FOUND' }])
    expect(mockWarning).toHaveBeenCalledTimes(1)
    // A second refusal on the same cell updates it without a new notice.
    expect(keepRefusedCell(err, { ...cell, value: 830 })).toBe(true)
    expect(listKept()).toMatchObject([{ value: 830 }])
    expect(mockWarning).toHaveBeenCalledTimes(1)
  })

  it('a cell that failed on the network or a server error is not kept', () => {
    expect(keepRefusedCell(new TypeError('Failed to fetch'), cell)).toBe(false)
    expect(keepRefusedCell(Object.assign(new Error('down'), { status: 503 }), cell)).toBe(false)
    expect(keepRefusedCell(Object.assign(new Error('auth'), { status: 401 }), cell)).toBe(false)
    expect(listKept()).toEqual([])
  })

  it('give the text of a body, and never the clear text of a protected value', () => {
    const body = [
      { type: 'p', children: [{ text: 'Line ' }, { text: 'one', bold: true }] },
      { type: 'p', children: [{ text: 'two' }] },
    ]
    expect(keptText({ kind: 'body', value: body })).toBe('Line one\ntwo')
    expect(keptText({ kind: 'cell', value: { v: 1, level: 'secret', ct: 'x', iv: 'y' } })).toBeNull()
  })
})
