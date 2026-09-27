import { describe, expect, it } from 'vitest'
import { render, screen } from '@testing-library/react'
import { Plate, PlateContent, usePlateEditor } from 'platejs/react'

import { ColumnKit } from '@/components/editor/plugins/column-kit'
import { DndKit } from '@/components/editor/plugins/dnd-kit'

const column = (id: string, text: string) => ({
  id,
  type: 'column',
  width: '50%',
  children: [{ id: `${id}-p`, type: 'p', children: [{ text }] }],
})

function Harness() {
  const editor = usePlateEditor({
    plugins: [...ColumnKit, ...DndKit],
    value: [
      { id: 'g', type: 'column_group', children: [column('a', 'Left'), column('b', 'Right')] },
    ] as never,
  })
  return (
    <Plate editor={editor}>
      <PlateContent />
    </Plate>
  )
}

describe('column drag handle', () => {
  it('shows on touch and on keyboard focus, not on hover only', () => {
    render(<Harness />)
    expect(screen.getByText('Left')).toBeInTheDocument()
    const handles = document.querySelectorAll('.group\\/column > div:first-child')
    expect(handles).toHaveLength(2)
    for (const handle of handles) {
      expect(handle).toHaveClass('pointer-coarse:opacity-100', 'focus-within:opacity-100')
    }
  })
})
