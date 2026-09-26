import { fireEvent, render, screen, waitFor } from '@testing-library/react'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { ApiError, listAuditEvents, listUsers, type AuditEntry } from '@/lib/api'
import { AuditLogView } from './AuditLogView'
import { AuditLogButton } from './AuditLogButton'

vi.mock('@/lib/api', async (importOriginal) => {
  const actual = await importOriginal<typeof import('@/lib/api')>()
  return {
    ApiError: actual.ApiError,
    listAuditEvents: vi.fn(),
    listUsers: vi.fn(),
  }
})

function entry(overrides: Partial<AuditEntry>): AuditEntry {
  return {
    id: 1,
    occurredAt: '2026-09-20T10:00:00Z',
    event: 'sign_in',
    category: 'sign_in',
    actorType: 'user',
    actorId: 'u1',
    actorLabel: 'lina@example.test',
    objectId: null,
    objectTitle: null,
    details: {},
    ...overrides,
  }
}

describe('AuditLogView', () => {
  beforeEach(() => {
    vi.mocked(listAuditEvents).mockReset()
    vi.mocked(listUsers).mockReset().mockResolvedValue([{ id: 'u1', email: 'lina@example.test' }])
  })

  it('tells what happened without naming what the reader cannot open', async () => {
    vi.mocked(listAuditEvents).mockResolvedValue({
      entries: [
        entry({ id: 3, event: 'sign_in_failed', actorType: 'anonymous', actorId: null, actorLabel: 'mallory@x.test' }),
        entry({
          id: 2,
          event: 'permission_granted',
          category: 'permissions',
          objectId: 'p1',
          objectTitle: null,
          details: { relation: 'editor', subjectLabel: 'sam@example.test' },
        }),
        entry({
          id: 1,
          event: 'share_link_created',
          category: 'sharing',
          objectId: 'p2',
          objectTitle: 'Holiday plans',
        }),
      ],
      nextCursor: null,
    })
    render(<AuditLogView />)

    expect(await screen.findByText(/failed to sign in/)).toBeInTheDocument()
    expect(screen.getByText('Someone as mallory@x.test')).toBeInTheDocument()
    expect(screen.getByText(/made sam@example.test editor of an item you cannot open/)).toBeInTheDocument()
    expect(screen.getByText(/created a share link to “Holiday plans”/)).toBeInTheDocument()
    // Read only: nothing offers to change or remove an event.
    expect(screen.queryByRole('button', { name: /delete|remove|edit/i })).toBeNull()
  })

  it('access/rate-limit-sign-in — a lockout reads as one sentence', async () => {
    vi.mocked(listAuditEvents).mockResolvedValue({
      entries: [
        entry({
          id: 4,
          event: 'sign_in_locked',
          actorType: 'anonymous',
          actorId: null,
          actorLabel: null,
          details: { surface: 'pairing', scope: 'address', address: '203.0.113.9', failures: 20, lockedSeconds: 30 },
        }),
      ],
      nextBefore: null,
    })
    render(<AuditLogView />)
    expect(
      await screen.findByText(/was blocked from pairing a device after 20 failed attempts from 203.0.113.9, for 30 s/),
    ).toBeInTheDocument()
  })

  it('asks the server again with the chosen filters', async () => {
    vi.mocked(listAuditEvents).mockResolvedValue({ entries: [], nextCursor: null })
    render(<AuditLogView />)
    await screen.findByText('Nothing recorded yet.')

    fireEvent.change(screen.getByLabelText('Kind of event'), { target: { value: 'sharing' } })
    await waitFor(() =>
      expect(listAuditEvents).toHaveBeenLastCalledWith(expect.objectContaining({ category: 'sharing' })),
    )
    await screen.findByLabelText('Person')
    await waitFor(() => expect(screen.getByRole('option', { name: 'lina@example.test' })).toBeInTheDocument())
    fireEvent.change(screen.getByLabelText('Person'), { target: { value: 'u1' } })
    await waitFor(() =>
      expect(listAuditEvents).toHaveBeenLastCalledWith(
        expect.objectContaining({ category: 'sharing', actor: 'u1' }),
      ),
    )
    fireEvent.change(screen.getByLabelText('To'), { target: { value: '2026-09-20' } })
    await waitFor(() => {
      const last = vi.mocked(listAuditEvents).mock.calls.at(-1)?.[0]
      // The whole chosen day is included: the bound is the next midnight.
      expect(last?.to).toBe(new Date('2026-09-21T00:00:00').toISOString())
    })
    expect(await screen.findByText('No event matches these filters.')).toBeInTheDocument()
  })

  it('pages back in time and keeps what it already showed', async () => {
    vi.mocked(listAuditEvents)
      .mockResolvedValueOnce({ entries: [entry({ id: 9 })], nextCursor: 'c9' })
      .mockResolvedValueOnce({ entries: [entry({ id: 4, event: 'data_exported', category: 'data' })], nextCursor: null })
    render(<AuditLogView />)

    fireEvent.click(await screen.findByRole('button', { name: 'Show older events' }))
    expect(await screen.findByText(/downloaded an export/)).toBeInTheDocument()
    expect(screen.getByText(/signed in/)).toBeInTheDocument()
    expect(listAuditEvents).toHaveBeenLastCalledWith(expect.objectContaining({ cursor: 'c9' }))
    expect(screen.queryByRole('button', { name: 'Show older events' })).toBeNull()
  })

  it('says the log is for administrators when the server hides it', async () => {
    vi.mocked(listAuditEvents).mockRejectedValue(new ApiError('Not found', 'NOT_FOUND', undefined, 404))
    render(<AuditLogView />)
    expect(await screen.findByText(/only available to administrators/)).toBeInTheDocument()
  })
})

describe('AuditLogButton', () => {
  beforeEach(() => {
    vi.mocked(listAuditEvents).mockReset()
  })

  it('stays hidden from non-administrators', async () => {
    vi.mocked(listAuditEvents).mockRejectedValue(new ApiError('Not found', 'NOT_FOUND', undefined, 404))
    render(<AuditLogButton onOpen={() => {}} />)
    await waitFor(() => expect(listAuditEvents).toHaveBeenCalled())
    expect(screen.queryByRole('button', { name: /audit log/i })).toBeNull()
  })

  it('opens the log for an administrator', async () => {
    vi.mocked(listAuditEvents).mockResolvedValue({ entries: [], nextCursor: null })
    const onOpen = vi.fn()
    render(<AuditLogButton onOpen={onOpen} />)
    fireEvent.click(await screen.findByRole('button', { name: /audit log/i }))
    expect(onOpen).toHaveBeenCalled()
  })
})
