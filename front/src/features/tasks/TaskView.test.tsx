import { fireEvent, render, screen, waitFor, within } from '@testing-library/react'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import * as assistant from '@/lib/assistant'
import type { Task } from '@/lib/assistant'
import { TaskView } from './TaskView'

vi.mock('@/lib/assistant', async (importOriginal) => {
  const actual = await importOriginal<typeof import('@/lib/assistant')>()
  return {
    ...actual,
    getTask: vi.fn(),
    decideTask: vi.fn(),
    retryTask: vi.fn(),
    stopTask: vi.fn(),
    undoTask: vi.fn(),
  }
})

const api = vi.mocked(assistant)

function task(patch: Partial<Task>): Task {
  return {
    id: 't1',
    request: 'Range mon carnet',
    status: 'running',
    model: { label: 'Llama', egress: 'local' },
    driver: 'model',
    plan: [],
    steps: [],
    pending: null,
    errorCode: null,
    undoReport: null,
    attachments: [],
    canUndo: false,
    createdAt: '2026-10-01T10:00:00Z',
    updatedAt: '2026-10-01T10:00:00Z',
    ...patch,
  }
}

const REVIEW = task({
  status: 'waiting',
  pending: {
    kind: 'review',
    callId: 'rows',
    databaseId: 'db',
    databaseTitle: 'Dépenses',
    columns: [
      { name: 'Date', type: 'date', options: [] },
      { name: 'Montant', type: 'number', options: [] },
    ],
    rows: [
      { title: 'Pain', values: { Date: '2026-03-02T00:00:00Z', Montant: 1.2 }, flags: {}, written: {} },
      { title: 'Cinéma', values: { Montant: 9 }, flags: { Date: 'ambiguous_date' }, written: { Date: '03/04' } },
      { title: 'Doublon', values: { Montant: 1 }, flags: {}, written: {} },
    ],
  },
})

describe('TaskView', () => {
  beforeEach(() => {
    for (const fn of Object.values(api)) if (vi.isMockFunction(fn)) fn.mockReset()
  })

  it('shows a batch to review, an ambiguous date flagged with what was read, and creates what the person corrected', async () => {
    api.decideTask.mockResolvedValue(task({ status: 'running' }))
    api.getTask.mockResolvedValue(task({ status: 'running' }))
    render(<TaskView taskId="t1" initial={REVIEW} onOpenLink={vi.fn()} />)

    const table = screen.getByRole('region', { name: 'Check before creating' })
    const date = within(table).getByLabelText('Row 2, Date')
    expect(date).toHaveValue('')
    expect(date).toHaveAttribute('aria-invalid', 'true')
    expect(within(table).getByText(/Ambiguous date: type it · Read: “03\/04”/)).toBeInTheDocument()
    expect(within(table).getByLabelText('Row 1, Date')).toHaveValue('2026-03-02')

    fireEvent.change(date, { target: { value: '2026-04-03' } })
    fireEvent.change(within(table).getByLabelText('Row 1, Montant'), { target: { value: '1,30' } })
    fireEvent.click(within(table).getByRole('button', { name: 'Remove row 3' }))
    fireEvent.click(within(table).getByRole('button', { name: 'Create 2 entries' }))

    await waitFor(() => expect(api.decideTask).toHaveBeenCalled())
    expect(api.decideTask).toHaveBeenCalledWith('t1', 'rows', 'create', [
      { title: 'Pain', values: { Date: '2026-03-02', Montant: '1,30' } },
      { title: 'Cinéma', values: { Date: '2026-04-03', Montant: '9' } },
    ])
  })

  it('asks before changing what exists, and a refusal sends nothing else', async () => {
    const waiting = task({
      status: 'waiting',
      pending: {
        kind: 'validation',
        callId: 'u1',
        tool: 'update_entries',
        items: [
          {
            id: 'e1',
            title: 'Électricité',
            kind: 'entry',
            databaseTitle: 'Factures',
            changes: [{ column: 'Montant', before: 80, after: 95 }],
          },
        ],
      },
    })
    api.decideTask.mockResolvedValue(task({ status: 'running' }))
    api.getTask.mockResolvedValue(task({ status: 'done' }))
    render(<TaskView taskId="t1" initial={waiting} onOpenLink={vi.fn()} />)

    const panel = screen.getByRole('region', { name: 'The assistant asks for your approval' })
    expect(within(panel).getByText('Factures › Électricité')).toBeInTheDocument()
    expect(within(panel).getByText('Montant: 80 → 95')).toBeInTheDocument()
    fireEvent.click(within(panel).getByRole('button', { name: 'Decline' }))
    await waitFor(() => expect(api.decideTask).toHaveBeenCalledWith('t1', 'u1', 'decline'))
  })

  it('words every change an agent wants to make to a dashboard', () => {
    const at = { x: 0, y: 0, w: 2, h: 3 }
    const waiting = task({
      status: 'waiting',
      pending: {
        kind: 'validation',
        callId: 'd1',
        tool: 'update_dashboard',
        items: [
          {
            id: 'b1',
            title: 'Serveur',
            kind: 'dashboard',
            changes: [
              { column: 'title', before: 'Serveur', after: 'Maison' },
              { column: 'widget', before: { type: 'text', ...at, config: { markdown: 'Ma note' } }, after: null },
              {
                column: 'widget',
                before: null,
                after: { type: 'metrics', ...at, x: 6, database: 'Factures', config: { aggregate: 'sum', property: 'Montant' } },
              },
              {
                column: 'widget',
                before: { type: 'live', ...at, config: { panel: 'music' } },
                after: { type: 'live', ...at, y: 3, config: { panel: 'server' } },
              },
            ],
          },
        ],
      },
    })
    render(<TaskView taskId="t1" initial={waiting} onOpenLink={vi.fn()} />)
    const lines = within(screen.getByRole('region', { name: 'The assistant asks for your approval' }))
      .getAllByRole('listitem')
      .map((l) => l.textContent)
    expect(lines).toContain('Title: Serveur → Maison')
    expect(lines).toContainEqual(expect.stringMatching(/^Widget removed: Text · Ma note, column 1 row 1/))
    expect(lines).toContainEqual(expect.stringMatching(/^New widget: .* · Factures · Sum · Montant, column 7 row 1/))
    expect(lines).toContainEqual(expect.stringMatching(/^Widget: .* · Music, column 1 row 1.* → .* · Server, column 1 row 4/))
  })

  it('names each file an agent wants to add, and where it goes', () => {
    const waiting = task({
      status: 'waiting',
      pending: {
        kind: 'validation',
        callId: 'f1',
        tool: 'add_files',
        items: [
          {
            id: 'p1',
            title: 'Serveur',
            kind: 'page',
            changes: [
              { column: 'schema.png', before: null, after: 'Schéma' },
              { column: 'plan.pdf', before: null, after: null },
            ],
          },
        ],
      },
    })
    render(<TaskView taskId="t1" initial={waiting} onOpenLink={vi.fn()} />)
    const panel = screen.getByRole('region', { name: 'The assistant asks for your approval' })
    expect(within(panel).getByText('New file under “Schéma”: schema.png')).toBeInTheDocument()
    expect(within(panel).getByText('New file: plan.pdf')).toBeInTheDocument()
  })

  it('links what each step read or created, and opens it', () => {
    const onOpenLink = vi.fn()
    render(
      <TaskView
        taskId="t1"
        initial={task({
          status: 'done',
          plan: ['Lire', 'Créer la base'],
          steps: [
            { kind: 'text', text: 'Je crée la base.' },
            {
              kind: 'tool',
              callId: 'db',
              tool: 'create_database',
              status: 'done',
              links: [{ id: 'd1', title: 'Dépenses', kind: 'database', change: 'created' }],
            },
          ],
        })}
        onOpenLink={onOpenLink}
      />,
    )
    expect(screen.getByRole('region', { name: 'Plan' })).toHaveTextContent('Créer la base')
    fireEvent.click(screen.getByRole('button', { name: 'Open Dépenses' }))
    expect(onOpenLink).toHaveBeenCalledWith(expect.objectContaining({ id: 'd1', kind: 'database' }))
  })

  it('undoes everything after a confirmation and says what was kept, and by whom', async () => {
    api.undoTask.mockResolvedValue(
      task({
        status: 'undone',
        undoReport: {
          undone: 2,
          kept: [{ id: 'e1', title: 'Électricité', kind: 'entry', reason: 'edited', by: ['Marie'] }],
        },
      }),
    )
    render(<TaskView taskId="t1" initial={task({ status: 'done', canUndo: true })} onOpenLink={vi.fn()} />)
    fireEvent.click(screen.getByRole('button', { name: 'Undo everything' }))
    expect(api.undoTask).not.toHaveBeenCalled()
    fireEvent.click(within(screen.getByRole('alertdialog')).getByRole('button', { name: 'Undo everything' }))
    expect(await screen.findByText('“Électricité” changed since by Marie, kept.')).toBeInTheDocument()
    expect(screen.getByText('2 changes undone.')).toBeInTheDocument()
    expect(screen.queryByRole('button', { name: 'Undo everything' })).not.toBeInTheDocument()
  })

  it('offers to retry a task cut by a restart or paused at the cap', async () => {
    api.retryTask.mockResolvedValue(task({ status: 'running' }))
    api.getTask.mockResolvedValue(task({ status: 'running' }))
    const { unmount } = render(
      <TaskView taskId="t1" initial={task({ status: 'interrupted' })} onOpenLink={vi.fn()} />,
    )
    expect(screen.getByText(/The server restarted during the task/)).toBeInTheDocument()
    fireEvent.click(screen.getByRole('button', { name: 'Retry' }))
    await waitFor(() => expect(api.retryTask).toHaveBeenCalledWith('t1'))
    unmount()

    render(
      <TaskView
        taskId="t1"
        initial={task({ status: 'paused', errorCode: 'LLM_SPENDING_CAP_REACHED' })}
        onOpenLink={vi.fn()}
      />,
    )
    expect(screen.getByText(/spending cap is reached: the task is paused/)).toBeInTheDocument()
  })
})
