import { describe, it, expect } from 'vitest'
import { render, screen } from '@testing-library/react'
import { Plate, PlateContent, usePlateEditor } from 'platejs/react'

import { TemplateButtonKit } from './template-button-kit'

function Harness({ readOnly }: { readOnly: boolean }) {
  const editor = usePlateEditor({
    plugins: TemplateButtonKit,
    value: [
      { type: 'template_button', label: 'Daily log', template: [], children: [{ text: '' }] },
    ],
  })
  return (
    <Plate editor={editor} readOnly={readOnly}>
      <PlateContent />
    </Plate>
  )
}

describe('TemplateButtonElement', () => {
  it('can be used and edited on an editable page', () => {
    render(<Harness readOnly={false} />)
    expect(screen.getByRole('button', { name: /Daily log/ })).toBeEnabled()
    expect(screen.getByRole('button', { name: 'Edit label' })).toBeInTheDocument()
  })

  it('is inert on a read-only page', () => {
    render(<Harness readOnly />)
    expect(screen.getByRole('button', { name: /Daily log/ })).toBeDisabled()
    expect(screen.queryByRole('button', { name: 'Edit label' })).toBeNull()
    expect(screen.queryByText('Set template')).toBeNull()
  })
})
