import { fireEvent, render, screen, waitFor, within } from '@testing-library/react'
import { MemoryRouter } from 'react-router'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { getAgentActivity, type AgentActivity } from '@/lib/api'
import { decideTask, undoTaskChange } from '@/lib/assistant'
import { AgentActivityDialog } from './AgentActivityDialog'

vi.mock('@/lib/api', async (importOriginal) => ({
  ...(({ ApiError, tooManyAttemptsMessage }) => ({ ApiError, tooManyAttemptsMessage }))(
    await importOriginal<typeof import('@/lib/api')>(),
  ),
  getAgentActivity: vi.fn(),
}))
vi.mock('@/lib/assistant', async (importOriginal) => ({
  ...(await importOriginal<typeof import('@/lib/assistant')>()),
  decideTask: vi.fn(),
  undoTask: vi.fn(),
  undoTaskChange: vi.fn(),
}))
vi.mock('sonner', () => ({ toast: { success: vi.fn(), error: vi.fn() } }))

const block = (id: string, title: string, blockType = 'page') => ({ id, title, blockType, alive: true })

const ACTIVITY: AgentActivity = {
  agent: {
    id: 'tok',
    name: 'Claude Code',
    connector: false,
    createdAt: '2026-11-01T10:00:00Z',
    expiresAt: '2026-12-01T10:00:00Z',
    lastUsedAt: '2026-11-24T10:00:00Z',
    revoked: false,
  },
  counts: { waiting: 1, done: 2, reads: 3 },
  alerts: [{ kind: 'newAddress', address: '203.0.113.9', since: '2026-11-24T09:00:00Z' }],
  tasks: [
    {
      id: 'task-1',
      request: 'Organiser mes dépenses',
      status: 'waiting',
      pending: {
        kind: 'validation',
        callId: 'a2',
        tool: 'update_entries',
        items: [
          {
            id: 'e2',
            title: 'Spotify',
            kind: 'entry',
            databaseTitle: 'Abonnements',
            changes: [{ column: 'Prix', before: '10', after: '12' }],
          },
        ],
      },
      createdAt: '2026-11-24T09:00:00Z',
      updatedAt: '2026-11-24T10:00:00Z',
      changes: [
        {
          opKey: 'a0/database',
          kind: 'created_database',
          block: block('db', 'Abonnements', 'collection'),
          before: null,
          after: { title: 'Abonnements' },
          at: '2026-11-24T09:00:00Z',
          undoneAt: null,
        },
        {
          opKey: 'a1',
          kind: 'modified_entry',
          block: block('e1', 'Netflix', 'entry'),
          before: { values: { Prix: '13' } },
          after: { values: { Prix: '15' } },
          at: '2026-11-24T09:30:00Z',
          undoneAt: null,
        },
      ],
    },
  ],
  reads: [{ block: block('bank', 'Banque'), at: '2026-11-24T09:00:00Z' }],
}

function open() {
  return render(
    <MemoryRouter>
      <AgentActivityDialog tokenId="tok" open onOpenChange={() => {}} />
    </MemoryRouter>,
  )
}

describe('AgentActivityDialog', () => {
  beforeEach(() => {
    vi.mocked(getAgentActivity).mockReset().mockResolvedValue(ACTIVITY)
    vi.mocked(undoTaskChange).mockReset().mockResolvedValue({ undone: true, kept: null })
    vi.mocked(decideTask).mockReset().mockResolvedValue({} as never)
  })

  it('shows the counters, the alert, each change and the folded reads', async () => {
    open()
    expect(await screen.findByText('Activity of Claude Code')).toBeInTheDocument()
    expect(screen.getByText('to approve').parentElement).toHaveTextContent('1')
    expect(screen.getByRole('alert')).toHaveTextContent('203.0.113.9')
    expect(screen.getByText('« Abonnements »')).toBeInTheDocument()
    expect(screen.getByText('Read 1 item')).toBeInTheDocument()

    fireEvent.click(screen.getByRole('button', { name: 'See the change' }))
    expect(screen.getByText('13')).toBeInTheDocument()
    expect(screen.getByText('15')).toBeInTheDocument()
  })

  it('undoes one line on its own, and answers the agent in place', async () => {
    open()
    const task = await screen.findByRole('region', { name: 'Organiser mes dépenses' })
    fireEvent.click(
      within(task).getByRole('button', { name: 'Undo: Changed the entry « Netflix »' }),
    )
    await waitFor(() => expect(undoTaskChange).toHaveBeenCalledWith('task-1', 'a1'))
    expect(getAgentActivity).toHaveBeenCalledTimes(2)

    // The change is shown before the person approves it.
    const proposed = within(task).getByTestId('agent-pending-change')
    expect(proposed).toHaveTextContent('Abonnements › Spotify')
    expect(proposed).toHaveTextContent('10')
    expect(proposed).toHaveTextContent('12')
    fireEvent.click(within(task).getByRole('button', { name: 'Approve' }))
    await waitFor(() => expect(decideTask).toHaveBeenCalledWith('task-1', 'a2', 'approve'))
  })
})
