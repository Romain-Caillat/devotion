import { describe, expect, it, vi } from 'vitest'
import { fireEvent, render, screen, within } from '@testing-library/react'

import type { Block } from '@/lib/types'

import { ActionStepsDialog } from './ActionStepsDialog'
import type { ActionProgram } from './model'

function block(id: string, type: Block['type'], title: string, properties: Record<string, unknown> = {}): Block {
  return {
    id,
    type,
    parentId: null,
    sortOrder: 0,
    version: 1,
    properties: { title, ...properties },
    encryptionTier: 0,
    alive: true,
    createdBy: null,
    updatedBy: null,
    createdAt: '',
    updatedAt: '',
  }
}

vi.mock('@/lib/api', () => ({
  listPageTree: vi.fn().mockResolvedValue([
    block('db-1', 'collection', 'Meetings', {
      schema: [
        { name: 'Date', type: 'date' },
        { name: 'Status', type: 'text' },
      ],
    }),
    block('page-1', 'page', 'Agenda template'),
  ]),
  getBlockGql: vi.fn().mockResolvedValue(null),
}))

const insertHere: ActionProgram = {
  version: 1,
  steps: [{ type: 'insertContent', id: 's1', target: { kind: 'here' }, content: [{ type: 'p', children: [{ text: '' }] }] }],
}

function open(program: ActionProgram, onSave = vi.fn()) {
  render(
    <ActionStepsDialog
      open
      onOpenChange={() => {}}
      label="New meeting"
      program={program}
      hostId="host-1"
      captureBelow={() => null}
      onSave={onSave}
    />,
  )
  return onSave
}

const steps = () => within(screen.getByRole('list', { name: 'Steps' })).getAllByRole('listitem')

describe('action steps editor', () => {
  it('adds, fills, reorders and removes steps, then saves them in order', async () => {
    const onSave = open(insertHere)
    fireEvent.change(screen.getByRole('combobox', { name: 'Type of the new step' }), {
      target: { value: 'createEntry' },
    })
    fireEvent.click(screen.getByRole('button', { name: 'Add step' }))
    expect(steps()).toHaveLength(2)
    // An entry needs its database before the button can be saved.
    expect(screen.getByRole('button', { name: 'Save' })).toBeDisabled()

    const database = await screen.findByRole('option', { name: 'Meetings' })
    fireEvent.change(database.closest('select')!, { target: { value: 'db-1' } })
    fireEvent.change(screen.getByRole('combobox', { name: 'Add a value' }), { target: { value: 'Date' } })
    fireEvent.change(screen.getByRole('textbox', { name: 'Date' }), { target: { value: '2026-10-01' } })

    fireEvent.click(screen.getByRole('button', { name: 'Move step 2 up' }))
    expect(within(steps()[0]).getByText('Create an entry in a database')).toBeInTheDocument()

    fireEvent.change(screen.getByRole('combobox', { name: 'Type of the new step' }), { target: { value: 'open' } })
    fireEvent.click(screen.getByRole('button', { name: 'Add step' }))
    fireEvent.click(screen.getByRole('button', { name: 'Remove step 2' }))

    fireEvent.click(screen.getByRole('button', { name: 'Save' }))
    const [label, saved] = onSave.mock.calls[0]
    expect(label).toBe('New meeting')
    expect(saved.steps.map((s: { type: string }) => s.type)).toEqual(['createEntry', 'open'])
    expect(saved.steps[0]).toMatchObject({ databaseId: 'db-1', values: { Date: '2026-10-01T00:00:00Z' } })
    expect(saved.steps[1].target).toEqual({ kind: 'previous' })
  })

  it('says when a chosen database is gone, and keeps a step it does not know', async () => {
    open({
      version: 1,
      steps: [
        { type: 'createEntry', id: 'a', databaseId: 'deleted-db', values: {} },
        { type: 'sendEmail', id: 'b', to: 'x' },
      ],
    })
    expect(await screen.findByText('Not found: deleted, or you no longer have access.')).toBeInTheDocument()
    expect(screen.getByText('This step comes from a newer version: it is kept as it is.')).toBeInTheDocument()
  })

  it('adds a template page insertion by default, found by search, and keeps an old copied block step', async () => {
    const onSave = open(insertHere)
    fireEvent.click(screen.getByRole('button', { name: 'Add step' }))
    const added = steps()[1]
    expect(within(added).getByText('Insert a template page')).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Save' })).toBeDisabled()

    await within(added).findByRole('option', { name: 'Agenda template' })
    fireEvent.change(within(added).getByRole('searchbox', { name: 'Search a page' }), { target: { value: 'zzz' } })
    expect(within(added).queryByRole('option', { name: 'Agenda template' })).toBeNull()
    fireEvent.change(within(added).getByRole('searchbox', { name: 'Search a page' }), { target: { value: 'agenda' } })
    fireEvent.change(within(added).getByRole('combobox', { name: 'Template page' }), { target: { value: 'page-1' } })
    fireEvent.change(within(added).getByRole('combobox', { name: 'Where' }), { target: { value: 'previous' } })

    fireEvent.click(screen.getByRole('button', { name: 'Save' }))
    const [, saved] = onSave.mock.calls[0]
    expect(saved.steps[0]).toEqual(insertHere.steps[0])
    expect(saved.steps[1]).toMatchObject({ type: 'insertTemplate', templateId: 'page-1', target: { kind: 'previous' } })
  })

  it('refuses an address that is not a web one', () => {
    open({ version: 1, steps: [{ type: 'open', id: 'a', target: { kind: 'url', url: 'javascript:alert(1)' } }] })
    expect(screen.getByText('Only addresses starting with http:// or https:// open.')).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Save' })).toBeDisabled()
  })
})
