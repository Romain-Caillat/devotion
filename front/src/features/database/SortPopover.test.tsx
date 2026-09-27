import { render, screen, fireEvent } from '@testing-library/react'
import { describe, it, expect, vi } from 'vitest'
import axe from 'axe-core'
import { SortPopover } from './SortPopover'
import type { Property } from '@/lib/types'

const schema: Property[] = [
  { name: 'Title', type: 'text' },
  { name: 'Amount', type: 'number' },
  { name: 'Due', type: 'date' },
]

describe('SortPopover', () => {
  it('adds a sort row with default asc direction', () => {
    const onChange = vi.fn()
    render(
      <SortPopover
        schema={schema}
        sorts={[]}
        onChange={onChange}
        open
        onOpenChange={vi.fn()}
      />,
    )
    fireEvent.click(screen.getByRole('button', { name: '+ Add sort' }))
    expect(onChange).toHaveBeenCalledWith([
      { property: 'Title', direction: 'asc' },
    ])
  })

  it('direction button toggles asc ↔ desc', () => {
    const onChange = vi.fn()
    render(
      <SortPopover
        schema={schema}
        sorts={[{ property: 'Amount', direction: 'asc' }]}
        onChange={onChange}
        open
        onOpenChange={vi.fn()}
      />,
    )
    fireEvent.click(
      screen.getByRole('button', {
        name: /Direction for Amount: asc/,
      }),
    )
    expect(onChange).toHaveBeenCalledWith([
      { property: 'Amount', direction: 'desc' },
    ])
  })

  it('↑ / ↓ buttons reorder the list', () => {
    const onChange = vi.fn()
    render(
      <SortPopover
        schema={schema}
        sorts={[
          { property: 'Amount', direction: 'asc' },
          { property: 'Due', direction: 'desc' },
        ]}
        onChange={onChange}
        open
        onOpenChange={vi.fn()}
      />,
    )
    // Move the second row up.
    fireEvent.click(screen.getByRole('button', { name: 'Move sort 2 up' }))
    expect(onChange).toHaveBeenCalledWith([
      { property: 'Due', direction: 'desc' },
      { property: 'Amount', direction: 'asc' },
    ])
  })

  it('remove button drops the sort', () => {
    const onChange = vi.fn()
    render(
      <SortPopover
        schema={schema}
        sorts={[{ property: 'Amount', direction: 'asc' }]}
        onChange={onChange}
        open
        onOpenChange={vi.fn()}
      />,
    )
    fireEvent.click(screen.getByRole('button', { name: 'Remove sort: Amount ascending' }))
    expect(onChange).toHaveBeenCalledWith([])
  })

  it('first row up button is disabled', () => {
    render(
      <SortPopover
        schema={schema}
        sorts={[{ property: 'Amount', direction: 'asc' }]}
        onChange={vi.fn()}
        open
        onOpenChange={vi.fn()}
      />,
    )
    expect(screen.getByRole('button', { name: 'Move sort 1 up' })).toBeDisabled()
  })

  it('passes axe-core with two rows rendered', async () => {
    render(
      <main>
        <SortPopover
          schema={schema}
          sorts={[
            { property: 'Amount', direction: 'asc' },
            { property: 'Due', direction: 'desc' },
          ]}
          onChange={vi.fn()}
          open
          onOpenChange={vi.fn()}
        />
      </main>,
    )
    const results = await axe.run({
      include: [['body']],
      exclude: [['[data-base-ui-focus-guard]']],
    } as unknown as string)
    expect(results.violations).toEqual([])
  })
})
