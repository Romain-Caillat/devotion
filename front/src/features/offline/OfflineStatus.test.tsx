import { describe, it, expect, vi, beforeEach } from 'vitest'
import { act, fireEvent, render, screen } from '@testing-library/react'
import { MemoryRouter } from 'react-router'

const mockUpdateBlock = vi.fn()
const mockGetPage = vi.fn()
const mockCreatePage = vi.fn()
const mockCreateEntry = vi.fn()
vi.mock('@/lib/api', () => ({
  updateBlock: (...a: unknown[]) => mockUpdateBlock(...a),
  replayTitle: async (id: string, title: string) => ({ data: await mockUpdateBlock(id, { title }), superseded: [] }),
  getPage: (...a: unknown[]) => mockGetPage(...a),
  createPage: (...a: unknown[]) => mockCreatePage(...a),
  createEntry: (...a: unknown[]) => mockCreateEntry(...a),
  pushLiveState: vi.fn(),
  ApiError: class extends Error {},
}))
vi.mock('sonner', () => ({ toast: { warning: vi.fn(), error: vi.fn(), success: vi.fn() } }))

import { addKept, listKept, resetKeptForTests, setKeptUser } from '@/lib/offline/kept'
import { flush, queueSave, resetSaveQueueForTests, setSaveQueueUser } from '@/lib/saveQueue'
import { OfflineStatus } from './OfflineStatus'

function renderStatus() {
  render(
    <MemoryRouter>
      <OfflineStatus />
    </MemoryRouter>,
  )
}

describe('OfflineStatus (platform/work-offline)', () => {
  beforeEach(() => {
    localStorage.clear()
    mockUpdateBlock.mockReset()
    mockGetPage.mockReset().mockReturnValue(new Promise(() => {}))
    resetSaveQueueForTests()
    resetKeptForTests()
    setKeptUser('u1')
    setSaveQueueUser('u1')
  })

  it('counts what waits for the server, and clears once it is sent', async () => {
    renderStatus()
    expect(screen.queryByText(/waiting/)).toBeNull()
    let resolve!: (b: unknown) => void
    mockUpdateBlock.mockReturnValue(new Promise((r) => (resolve = r)))
    act(() => {
      queueSave({ blockId: 'p1', field: 'title', value: 'A', base: '""' })
      queueSave({ blockId: 'p2', field: 'content', value: [], base: '[]' })
    })
    expect(screen.getByText('2 changes waiting')).toBeTruthy()
    const sending = flush('p1', 'title')
    await act(async () => {
      resolve({ id: 'p1', properties: { title: 'A' } })
      await sending
    })
    expect(screen.getByText('1 change waiting')).toBeTruthy()
  })

  it('lists kept versions; abandoning one removes it', () => {
    addKept({ kind: 'cell', target: 'e1', title: 'Loyer', cell: 'Montant', value: 820, code: 'NOT_FOUND' })
    renderStatus()
    fireEvent.click(screen.getByText('1 to recover'))
    expect(screen.getByText('Loyer')).toBeTruthy()
    expect(screen.getByText('Not found or no longer accessible')).toBeTruthy()
    expect(screen.getByText('820')).toBeTruthy()
    fireEvent.click(screen.getByRole('button', { name: 'Abandon' }))
    expect(listKept()).toEqual([])
    expect(screen.queryByText('1 to recover')).toBeNull()
  })

  it('an entry created offline and refused comes back whole, in its database', async () => {
    const common = { target: 'e9', title: '', code: 'NOT_FOUND', origin: 'createEntry' as const, parent: 'c1' }
    addKept({ ...common, kind: 'title', value: 'Facture EDF' })
    addKept({ ...common, kind: 'cell', cell: 'Montant', value: 42 })
    mockCreateEntry.mockResolvedValue({ id: 'e10', type: 'page', parentId: 'c1', properties: { title: 'Facture EDF' } })
    renderStatus()
    fireEvent.click(screen.getByText('2 to recover'))
    expect(screen.getAllByRole('listitem')).toHaveLength(1)
    await act(async () => {
      fireEvent.click(screen.getByRole('button', { name: 'Re-create the entry' }))
    })
    expect(mockCreateEntry).toHaveBeenCalledWith('c1', { title: 'Facture EDF', values: { Montant: 42 } })
    expect(listKept()).toEqual([])
  })
})
