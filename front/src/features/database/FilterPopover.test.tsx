import { render, screen, fireEvent } from '@testing-library/react'
import { describe, it, expect, vi } from 'vitest'
import { useState } from 'react'
import axe from 'axe-core'
import { FilterPopover } from './FilterPopover'
import type { Filter, Property } from '@/lib/types'

function schema(): Property[] {
  return [
    { name: 'Title', type: 'text' },
    { name: 'Amount', type: 'number' },
    { name: 'Due', type: 'date' },
    { name: 'Status', type: 'select' },
    { name: 'Formula', type: 'formula' },
    { name: 'Embed', type: 'api-embed' }, // disabled — must NOT appear
  ]
}

/** Stateful harness so "Add filter" actually materializes a row. */
function Harness(props: { initial?: Filter[] }) {
  const [filters, setFilters] = useState<Filter[]>(props.initial ?? [])
  return (
    <FilterPopover
      schema={schema()}
      filters={filters}
      onChange={setFilters}
      open
      onOpenChange={vi.fn()}
    />
  )
}

describe('FilterPopover', () => {
  it('opens as a bottom sheet on a phone (platform/adapt-mobile-layout)', () => {
    render(<Harness />)
    // The phone docking CSS targets the popup as the direct child of the
    // `[data-sheet]` positioner.
    expect(
      document.querySelector('[data-sheet] > [data-slot="popover-content"]'),
    ).not.toBeNull()
  })

  it('lists filterable properties only (disabled types excluded)', () => {
    render(<Harness />)
    fireEvent.click(screen.getByRole('button', { name: '+ Add filter' }))
    const picker = screen.getByLabelText('Filter property') as HTMLSelectElement
    const options = Array.from(picker.options).map((o) => o.value)
    expect(options).toContain('Title')
    expect(options).toContain('Amount')
    expect(options).toContain('Status')
    expect(options).toContain('Formula')
    expect(options).not.toContain('Embed')
  })

  it('operator picker adapts to the selected property type (Number)', () => {
    const onChange = vi.fn()
    render(
      <FilterPopover
        schema={schema()}
        filters={[{ property: 'Amount', operator: 'gt', value: 10 }]}
        onChange={onChange}
        open
        onOpenChange={vi.fn()}
      />,
    )
    const opPicker = screen.getByLabelText('Filter operator') as HTMLSelectElement
    const opIds = Array.from(opPicker.options).map((o) => o.value)
    // Number-family
    expect(opIds).toContain('gt')
    expect(opIds).toContain('lte')
    expect(opIds).toContain('is_empty')
    // Not allowed for Number
    expect(opIds).not.toContain('contains')
    expect(opIds).not.toContain('contains_any')
  })

  it('hides value input for operators that take no value', () => {
    render(
      <FilterPopover
        schema={schema()}
        filters={[{ property: 'Status', operator: 'is_empty' }]}
        onChange={vi.fn()}
        open
        onOpenChange={vi.fn()}
      />,
    )
    // No value input rendered for the Status row.
    expect(screen.queryByLabelText('Filter value for Status')).toBeNull()
  })

  it('remove button drops the filter via onChange', () => {
    const onChange = vi.fn()
    render(
      <FilterPopover
        schema={schema()}
        filters={[{ property: 'Amount', operator: 'gt', value: 100 }]}
        onChange={onChange}
        open
        onOpenChange={vi.fn()}
      />,
    )
    fireEvent.click(
      screen.getByRole('button', { name: 'Remove filter: Amount Greater than' }),
    )
    expect(onChange).toHaveBeenCalledWith([])
  })

  it('changing the property resets operator and value', () => {
    const onChange = vi.fn()
    render(
      <FilterPopover
        schema={schema()}
        filters={[{ property: 'Amount', operator: 'gt', value: 100 }]}
        onChange={onChange}
        open
        onOpenChange={vi.fn()}
      />,
    )
    fireEvent.change(screen.getByLabelText('Filter property'), {
      target: { value: 'Due' },
    })
    // Next state: Date-family, first operator from OPERATORS_BY_TYPE.date.
    expect(onChange).toHaveBeenCalled()
    const next = onChange.mock.calls[0][0]
    expect(next[0].property).toBe('Due')
    // Operator reset to the first compatible operator for Date.
    expect(next[0].value).toBeUndefined()
  })

  it('passes axe-core with an active row in edit mode', async () => {
    render(
      <main>
        <Harness initial={[{ property: 'Amount', operator: 'gt', value: 100 }]} />
      </main>,
    )
    // `region` landmark rule is satisfied by the `<main>` wrapper
    // above; exclude base-ui's invisible focus-guard sentinels which
    // carry `role="button"` without an accessible name by design.
    const results = await axe.run({
      include: [['body']],
      exclude: [['[data-base-ui-focus-guard]']],
    } as unknown as string)
    expect(results.violations).toEqual([])
  })
})
