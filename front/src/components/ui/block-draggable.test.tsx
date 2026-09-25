import { describe, it, expect } from 'vitest'
import { fireEvent, render, waitFor } from '@testing-library/react'
import { Plate, PlateContent, usePlateEditor } from 'platejs/react'

import { BasicBlocksKit } from '@/components/editor/plugins/basic-blocks-kit'
import { BlockSelectionKit } from '@/components/editor/plugins/block-selection-kit'
import { DndKit } from '@/components/editor/plugins/dnd-kit'
import { SlashKit } from '@/components/editor/plugins/slash-kit'

function Harness() {
  const editor = usePlateEditor({
    plugins: [...BasicBlocksKit, ...BlockSelectionKit, ...DndKit, ...SlashKit],
    value: [
      { type: 'h1', children: [{ text: 'One' }] },
      { type: 'p', children: [{ text: 'Two' }] },
    ],
  })
  return (
    <Plate editor={editor}>
      <PlateContent />
    </Plate>
  )
}

describe('block gutter — "Add block below"', () => {
  it('opens the insert menu on a new line below the block', async () => {
    const { container, getAllByRole } = render(<Harness />)
    fireEvent.click(getAllByRole('button', { name: 'Add block below' })[0])

    await waitFor(() => {
      expect(container.querySelector('[role="combobox"]')).toBeTruthy()
    })
    // Both original blocks keep their text; a third line now holds the menu.
    expect(container.textContent).toContain('One')
    expect(container.textContent).toContain('Two')
    expect(getAllByRole('button', { name: 'Add block below' })).toHaveLength(3)
  })
})
