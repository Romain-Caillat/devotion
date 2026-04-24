import { render, screen, fireEvent } from '@testing-library/react'
import { describe, it, expect, vi } from 'vitest'
import axe from 'axe-core'
import { GroupPopover } from './GroupPopover'
import type { Property } from '@/lib/types'

describe('GroupPopover', () => {
  it('lists only Select-typed properties plus None', () => {
    const schema: Property[] = [
      { name: 'Title', type: 'text' },
      { name: 'Amount', type: 'number' },
      { name: 'Status', type: 'select' },
      { name: 'Priority', type: 'select' },
    ]
    render(
      <GroupPopover
        schema={schema}
        groupBy={null}
        onChange={vi.fn()}
        open
        onOpenChange={vi.fn()}
      />,
    )
    const picker = screen.getByLabelText('Group by property') as HTMLSelectElement
    const values = Array.from(picker.options).map((o) => o.value)
    expect(values).toEqual(['', 'Status', 'Priority'])
  })

  it('selecting "None" resets groupBy to null', () => {
    const onChange = vi.fn()
    render(
      <GroupPopover
        schema={[
          { name: 'Title', type: 'text' },
          { name: 'Status', type: 'select' },
        ]}
        groupBy="Status"
        onChange={onChange}
        open
        onOpenChange={vi.fn()}
      />,
    )
    fireEvent.change(screen.getByLabelText('Group by property'), {
      target: { value: '' },
    })
    expect(onChange).toHaveBeenCalledWith(null)
  })

  it('selecting a Select property updates groupBy', () => {
    const onChange = vi.fn()
    render(
      <GroupPopover
        schema={[
          { name: 'Title', type: 'text' },
          { name: 'Status', type: 'select' },
        ]}
        groupBy={null}
        onChange={onChange}
        open
        onOpenChange={vi.fn()}
      />,
    )
    fireEvent.change(screen.getByLabelText('Group by property'), {
      target: { value: 'Status' },
    })
    expect(onChange).toHaveBeenCalledWith('Status')
  })

  it('disables picker with hint when no Select column exists', () => {
    render(
      <GroupPopover
        schema={[
          { name: 'Title', type: 'text' },
          { name: 'Amount', type: 'number' },
        ]}
        groupBy={null}
        onChange={vi.fn()}
        open
        onOpenChange={vi.fn()}
      />,
    )
    expect(screen.getByText(/Add a Select column/)).toBeInTheDocument()
    expect(screen.queryByLabelText('Group by property')).toBeNull()
  })

  it('passes axe-core with Select properties rendered', async () => {
    render(
      <main>
        <GroupPopover
          schema={[
            { name: 'Title', type: 'text' },
            { name: 'Status', type: 'select' },
          ]}
          groupBy="Status"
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
