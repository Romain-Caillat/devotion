import { render, screen } from '@testing-library/react'
import { describe, expect, it, vi } from 'vitest'
import { i18n } from '@/i18n'
import type { Property } from '@/lib/types'
import { ColumnsPopover } from './ColumnsPopover'

const schema: Property[] = [
  { name: 'Title', type: 'text' },
  { name: 'Due', type: 'date' },
  { name: 'Amount', type: 'number' },
]

function renderWith(hidden: string[]) {
  return render(
    <ColumnsPopover
      schema={schema}
      hiddenProperties={hidden}
      onChange={vi.fn()}
      open={false}
      onOpenChange={vi.fn()}
    />,
  )
}

describe('ColumnsPopover', () => {
  it('counts hidden columns in the trigger', () => {
    renderWith(['Due'])
    expect(screen.getByRole('button', { name: 'Columns' })).toHaveTextContent('Columns (1 hidden)')
  })

  it('says how many columns are hidden, with French plurals', async () => {
    await i18n.changeLanguage('fr')
    const { unmount } = renderWith(['Due'])
    expect(screen.getByRole('button', { name: 'Colonnes' })).toHaveTextContent(
      'Colonnes (1 masquée)',
    )
    unmount()
    renderWith(['Due', 'Amount'])
    expect(screen.getByRole('button', { name: 'Colonnes' })).toHaveTextContent(
      'Colonnes (2 masquées)',
    )
  })
})
