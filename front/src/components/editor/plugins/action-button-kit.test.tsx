import { afterEach, describe, expect, it, vi } from 'vitest'
import { fireEvent, render, screen, waitFor } from '@testing-library/react'
import { Plate, PlateContent, usePlateEditor } from 'platejs/react'
import type { Value } from 'platejs'
import { toast } from 'sonner'

import { runActions, type ActionRunReport } from '@/lib/api'

import { ActionButtonKit, ActionButtonPlugin } from './action-button-kit'

vi.mock('@/lib/api', () => ({
  runActions: vi.fn(),
  listPageTree: vi.fn().mockResolvedValue([]),
  getBlockGql: vi.fn().mockResolvedValue(null),
}))
vi.mock('sonner', () => ({ toast: { error: vi.fn(), success: vi.fn() } }))

const run = vi.mocked(runActions)

let current: { children: Value } | null = null

function Harness({ value, readOnly = false }: { value: Value; readOnly?: boolean }) {
  const editor = usePlateEditor({ plugins: ActionButtonKit, value })
  editor.setOption(ActionButtonPlugin, 'hostPageId', 'host-1')
  current = editor
  return (
    <Plate editor={editor} readOnly={readOnly}>
      <PlateContent />
    </Plate>
  )
}

const legacy = {
  type: 'template_button',
  label: 'Daily log',
  template: [{ type: 'h2', children: [{ text: 'Log' }] }],
  children: [{ text: '' }],
}

function report(partial: Partial<ActionRunReport>): ActionRunReport {
  return { outcome: 'done', steps: [], ...partial }
}

afterEach(() => {
  vi.clearAllMocks()
})

describe('action button', () => {
  it('runs a former template button as one step inserting its template below it', async () => {
    run.mockResolvedValue(
      report({
        steps: [
          {
            id: 'legacy-template',
            type: 'insertContent',
            status: 'done',
            insert: [{ type: 'h2', children: [{ text: 'Log' }] }],
          },
        ],
      }),
    )
    render(<Harness value={[legacy, { type: 'p', children: [{ text: 'after' }] }] as Value} />)
    fireEvent.click(screen.getByRole('button', { name: /Daily log/ }))

    await waitFor(() => expect(current!.children).toHaveLength(3))
    const sent = run.mock.calls[0]
    expect(sent[0]).toBe('host-1')
    expect(sent[1].actions).toEqual({
      version: 1,
      steps: [{ type: 'insertContent', id: 'legacy-template', target: { kind: 'here' }, content: legacy.template }],
    })
    expect(current!.children[1]).toMatchObject({ type: 'h2', children: [{ text: 'Log' }] })
    expect(current!.children[2]).toMatchObject({ children: [{ text: 'after' }] })
  })

  it('opens the page the run produced', async () => {
    const onNavigate = vi.fn()
    window.addEventListener('devotion:navigate-page', onNavigate)
    run.mockResolvedValue(report({ open: { kind: 'page', pageId: 'entry-9' } }))
    const button = {
      type: 'template_button',
      label: 'New meeting',
      actions: { version: 1, steps: [{ type: 'open', id: 'a', target: { kind: 'page', pageId: 'entry-9' } }] },
      children: [{ text: '' }],
    }
    render(<Harness value={[button] as Value} />)
    fireEvent.click(screen.getByRole('button', { name: /New meeting/ }))
    await waitFor(() => expect(onNavigate).toHaveBeenCalled())
    expect((onNavigate.mock.calls[0][0] as CustomEvent).detail).toEqual({ pageId: 'entry-9' })
    window.removeEventListener('devotion:navigate-page', onNavigate)
  })

  it('keeps what ran and names the step that stopped the run', async () => {
    run.mockResolvedValue(
      report({
        outcome: 'failed',
        failedStep: 2,
        steps: [
          { id: 'a', type: 'insertContent', status: 'done', insert: [{ type: 'p', children: [{ text: 'kept' }] }] },
          { id: 'b', type: 'createEntry', status: 'failed', code: 'NOT_FOUND' },
          { id: 'c', type: 'open', status: 'skipped' },
        ],
      }),
    )
    const button = {
      type: 'template_button',
      label: 'New meeting',
      actions: {
        version: 1,
        steps: [
          { type: 'insertContent', id: 'a', target: { kind: 'here' }, content: [] },
          { type: 'createEntry', id: 'b', databaseId: 'gone', values: {} },
          { type: 'open', id: 'c', target: { kind: 'previous' } },
        ],
      },
      children: [{ text: '' }],
    }
    render(<Harness value={[button] as Value} />)
    fireEvent.click(screen.getByRole('button', { name: /New meeting/ }))
    await waitFor(() => expect(toast.error).toHaveBeenCalled())
    const message = vi.mocked(toast.error).mock.calls[0][0] as string
    expect(message).toContain('step 2')
    expect(message).toContain('not found')
    expect(message).toContain('stay done')
    expect(current!.children[1]).toMatchObject({ children: [{ text: 'kept' }] })
  })

  it('does not claim earlier steps stay done when the first one fails', async () => {
    run.mockResolvedValue(
      report({
        outcome: 'failed',
        failedStep: 1,
        steps: [
          { id: 'a', type: 'insertTemplate', status: 'failed', code: 'NOT_FOUND' },
          { id: 'b', type: 'open', status: 'skipped' },
        ],
      }),
    )
    const button = {
      type: 'template_button',
      label: 'Weekly',
      actions: {
        version: 1,
        steps: [
          { type: 'insertTemplate', id: 'a', target: { kind: 'here' }, templateId: 'gone' },
          { type: 'open', id: 'b', target: { kind: 'previous' } },
        ],
      },
      children: [{ text: '' }],
    }
    render(<Harness value={[button] as Value} />)
    fireEvent.click(screen.getByRole('button', { name: /Weekly/ }))
    await waitFor(() => expect(toast.error).toHaveBeenCalled())
    const message = vi.mocked(toast.error).mock.calls[0][0] as string
    expect(message).toContain('step 1')
    expect(message).not.toContain('stay done')
  })

  it('does not run a step from a newer version, and says why', async () => {
    const button = {
      type: 'template_button',
      label: 'Future',
      actions: { version: 1, steps: [{ type: 'sendEmail', id: 'a' }] },
      children: [{ text: '' }],
    }
    render(<Harness value={[button] as Value} />)
    fireEvent.click(screen.getByRole('button', { name: /Future/ }))
    await waitFor(() => expect(toast.error).toHaveBeenCalled())
    expect(vi.mocked(toast.error).mock.calls[0][0]).toContain('newer version')
    expect(run).not.toHaveBeenCalled()
  })

  it('edits its steps from its menu, and is inert on a read-only page', async () => {
    const { unmount } = render(<Harness value={[legacy] as Value} />)
    fireEvent.contextMenu(screen.getByRole('button', { name: /Daily log/ }))
    fireEvent.click(await screen.findByRole('menuitem', { name: 'Edit steps…' }))
    expect(await screen.findByRole('dialog', { name: 'Action button' })).toBeInTheDocument()
    unmount()

    render(<Harness value={[legacy] as Value} readOnly />)
    const button = screen.getByRole('button', { name: /Daily log/ })
    expect(button).toBeDisabled()
    fireEvent.contextMenu(button)
    expect(screen.queryByRole('menuitem', { name: 'Edit steps…' })).toBeNull()
  })
})
