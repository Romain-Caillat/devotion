import { act, fireEvent, render, screen, waitFor } from '@testing-library/react'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { MemoryRouter, Route, Routes } from 'react-router'
import type { GlobalMatch, GlobalQueryResult } from '@/lib/api'
import type { Block } from '@/lib/types'
import type { BlockChangeEvent } from '@/lib/useBlockChangeSubscription'

vi.mock('@/lib/api', async () => {
  const actual = await vi.importActual<typeof import('@/lib/api')>('@/lib/api')
  return {
    ApiError: actual.ApiError,
    parseSavedQuery: actual.parseSavedQuery,
    getPage: vi.fn(),
    getGlobalViewResults: vi.fn(),
    setGlobalViewQuery: vi.fn(),
  }
})

let pushEvent: (e: BlockChangeEvent) => void = () => {}
vi.mock('@/lib/useBlockChangeSubscription', () => ({
  useBlockChangeSubscription: (cb: (e: BlockChangeEvent) => void) => {
    pushEvent = cb
  },
}))

vi.mock('@/features/permissions', () => ({
  useEffectiveRole: () => 'owner',
  ShareDialog: () => null,
}))

import { getGlobalViewResults, getPage, setGlobalViewQuery } from '@/lib/api'
import { GlobalViewPage } from './GlobalViewPage'

function view(query: unknown): Block {
  return {
    id: 'v1',
    type: 'global-view',
    parentId: null,
    sortOrder: 0,
    version: 1,
    properties: { title: 'Due soon', query },
    encryptionTier: 4,
    alive: true,
    createdBy: 'me',
    updatedBy: null,
    createdAt: '2026-09-01T00:00:00Z',
    updatedAt: '2026-09-01T00:00:00Z',
  }
}

function match(entryId: string, title: string, db: string, date: string): GlobalMatch {
  return { entryId, entryTitle: title, databaseId: db, property: 'Due', tag: 'is-deadline', valueDate: date }
}

function answer(matches: GlobalMatch[]): GlobalQueryResult {
  const titles: Record<string, string> = { bills: 'Bills', admin: 'Admin' }
  const ids = [...new Set(matches.map((m) => m.databaseId))]
  return { matches, databases: ids.map((id) => ({ id, title: titles[id] })), truncated: false }
}

function renderPage() {
  return render(
    <MemoryRouter initialEntries={['/view/v1']}>
      <Routes>
        <Route path="/view/:id" element={<GlobalViewPage />} />
      </Routes>
    </MemoryRouter>,
  )
}

describe('GlobalViewPage', () => {
  beforeEach(() => {
    vi.clearAllMocks()
    vi.mocked(getPage).mockResolvedValue(view({ tags: ['is-deadline'], conditions: [] }))
  })

  it('shows the saved question answered, one group per database, and follows an entry change live', async () => {
    vi.mocked(getGlobalViewResults).mockResolvedValueOnce(
      answer([match('e1', 'Passport', 'admin', '2026-10-01T00:00:00Z'), match('e2', 'Electricity', 'bills', '2026-10-05T00:00:00Z')]),
    )
    renderPage()
    expect(await screen.findByText('Passport')).toBeInTheDocument()
    expect(screen.getByRole('heading', { name: 'Admin' })).toBeInTheDocument()
    expect(screen.getByRole('heading', { name: 'Bills' })).toBeInTheDocument()

    vi.mocked(getGlobalViewResults).mockResolvedValueOnce(
      answer([match('e2', 'Electricity', 'bills', '2026-10-05T00:00:00Z')]),
    )
    act(() => {
      pushEvent({ id: 'e1', eventType: 'UPDATE', blockType: 'page', parentId: 'admin', collectionId: 'admin' })
    })
    await waitFor(() => expect(screen.queryByText('Passport')).not.toBeInTheDocument())
    expect(screen.getByText('Electricity')).toBeInTheDocument()
  })

  it('says what a view is, with translated tags, and how to feed an empty one', async () => {
    vi.mocked(getGlobalViewResults).mockResolvedValue(answer([]))
    renderPage()
    await screen.findByText(/nothing matches/i)
    expect(screen.getByText(/from all your databases into one list/i)).toBeInTheDocument()
    expect(screen.getByText(/Advanced › Semantic Tags/)).toBeInTheDocument()
    const deadline = screen.getByRole('button', { name: 'Deadline' })
    expect(deadline).toHaveAttribute('aria-pressed', 'true')
    expect(deadline).toHaveAttribute('title', 'Date properties that appear in the global calendar')
  })

  it('ignores changes that cannot alter the answer', async () => {
    vi.mocked(getGlobalViewResults).mockResolvedValue(answer([]))
    renderPage()
    await screen.findByText(/nothing matches/i)
    const calls = vi.mocked(getGlobalViewResults).mock.calls.length
    act(() => {
      pushEvent({ id: 'p9', eventType: 'UPDATE', blockType: 'page', parentId: null, collectionId: null })
    })
    await new Promise((r) => setTimeout(r, 300))
    expect(vi.mocked(getGlobalViewResults).mock.calls.length).toBe(calls)
  })

  it('saves an edited question in the wire shape and re-asks it', async () => {
    vi.mocked(getGlobalViewResults).mockResolvedValue(answer([]))
    const updated = view({
      tags: ['is-deadline', 'is-event'],
      conditions: [{ kind: 'date', op: 'gte', value: '2026-10-01T00:00:00Z' }],
    })
    vi.mocked(setGlobalViewQuery).mockResolvedValue(updated)
    renderPage()
    await screen.findByText(/nothing matches/i)

    const save = screen.getByRole('button', { name: 'Save view' })
    expect(save).toBeDisabled()
    fireEvent.click(screen.getByRole('button', { name: 'Event' }))
    fireEvent.click(screen.getByRole('button', { name: /add condition/i }))
    // Incomplete condition: nothing to save yet.
    expect(save).toBeDisabled()
    fireEvent.change(screen.getByLabelText('Value'), { target: { value: '2026-10-01' } })
    expect(save).toBeEnabled()
    const before = vi.mocked(getGlobalViewResults).mock.calls.length
    fireEvent.click(save)

    await waitFor(() =>
      expect(setGlobalViewQuery).toHaveBeenCalledWith('v1', {
        tags: ['is-deadline', 'is-event'],
        conditions: [{ kind: 'date', op: 'gte', value: '2026-10-01T00:00:00Z' }],
      }),
    )
    await waitFor(() =>
      expect(vi.mocked(getGlobalViewResults).mock.calls.length).toBeGreaterThan(before),
    )
    await waitFor(() => expect(save).toBeDisabled())
  })
})
