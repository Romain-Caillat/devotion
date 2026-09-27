import { describe, expect, it } from 'vitest'
import { fireEvent, render, screen, waitFor } from '@testing-library/react'
import type { PlateEditor } from 'platejs/react'
import { Plate, PlateContent, usePlateEditor } from 'platejs/react'

import { DndKit } from '@/components/editor/plugins/dnd-kit'
import { TableKit } from '@/components/editor/plugins/table-kit'

const cell = (id: string, text: string) => ({
  id,
  type: 'td',
  children: [{ id: `${id}-p`, type: 'p', children: [{ text }] }],
})

const value = [
  {
    id: 't',
    type: 'table',
    children: [
      { id: 'r1', type: 'tr', children: [cell('c1', 'A1'), cell('c2', 'B1')] },
      { id: 'r2', type: 'tr', children: [cell('c3', 'A2'), cell('c4', 'B2')] },
    ],
  },
]

let editor: PlateEditor

function Harness() {
  editor = usePlateEditor({ plugins: [...TableKit, ...DndKit], value: value as never })
  return (
    <Plate editor={editor}>
      <PlateContent />
    </Plate>
  )
}

type Node = { id?: string; type?: string; text?: string; children?: Node[] }
const rows = () => (editor.children[0] as Node).children!
const texts = () => rows().map((row) => JSON.stringify(row).match(/"text":"([^"]*)"/g)?.join(','))
const ids = (node: Node): string[] =>
  [node.id, ...(node.children ?? []).flatMap(ids)].filter(Boolean) as string[]

async function openRowMenu(index: number) {
  fireEvent.contextMenu(screen.getAllByRole('button', { name: 'Row actions' })[index])
  return screen.findByRole('menu')
}

describe('editor table row menu', () => {
  it('inserts a row above and below from the grip menu', async () => {
    render(<Harness />)
    await openRowMenu(0)
    fireEvent.click(screen.getByRole('menuitem', { name: 'Insert row below' }))
    await waitFor(() => expect(rows()).toHaveLength(3))
    expect(texts()[0]).toContain('A1')
    expect(texts()[2]).toContain('A2')

    await openRowMenu(0)
    fireEvent.click(screen.getByRole('menuitem', { name: 'Insert row above' }))
    await waitFor(() => expect(rows()).toHaveLength(4))
    expect(texts()[1]).toContain('A1')
  })

  it('duplicates a row below itself with fresh ids', async () => {
    render(<Harness />)
    await openRowMenu(0)
    fireEvent.click(screen.getByRole('menuitem', { name: 'Duplicate row' }))
    await waitFor(() => expect(rows()).toHaveLength(3))
    expect(texts()[1]).toBe(texts()[0])
    const original = ids(rows()[0])
    for (const id of ids(rows()[1])) expect(original).not.toContain(id)
  })

  it('deletes the row, and opens from the keyboard on the focused grip', async () => {
    render(<Harness />)
    const grip = screen.getAllByRole('button', { name: 'Row actions' })[1]
    grip.focus()
    fireEvent.keyDown(grip, { key: 'F10', shiftKey: true })
    fireEvent.click(await screen.findByRole('menuitem', { name: 'Delete row' }))
    await waitFor(() => expect(rows()).toHaveLength(1))
    expect(texts()[0]).toContain('A1')
  })
})
