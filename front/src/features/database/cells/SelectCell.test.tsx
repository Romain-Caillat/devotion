import { render, screen, fireEvent } from '@testing-library/react'
import { describe, it, expect, vi } from 'vitest'
import axe from 'axe-core'
import { SelectCell } from './SelectCell'
import type { Property } from '@/lib/types'

const property: Property = {
  name: 'Status',
  type: 'select',
  options: [
    { id: '00000000-0000-0000-0000-000000000001', name: 'Open', color: 'blue' },
    { id: '00000000-0000-0000-0000-000000000002', name: 'Done', color: 'green' },
  ],
}

describe('SelectCell', () => {
  it('renders the stored option as a coloured chip', () => {
    render(
      <SelectCell
        property={property}
        value="Open"
        onCommit={vi.fn()}
        ariaLabel="Status"
      />,
    )
    expect(screen.getByRole('button', { name: 'Status' })).toHaveTextContent('Open')
  })

  it('renders an em-dash when the cell is empty', () => {
    render(
      <SelectCell
        property={property}
        value={null}
        onCommit={vi.fn()}
        ariaLabel="Status"
      />,
    )
    expect(screen.getByRole('button', { name: 'Status' })).toHaveTextContent('—')
  })

  it('renders an orphan value as a neutral chip with a tooltip', () => {
    render(
      <SelectCell
        property={property}
        value="Old"
        onCommit={vi.fn()}
        ariaLabel="Status"
      />,
    )
    const chip = screen.getByTitle(/no longer a declared option/i)
    expect(chip).toHaveTextContent('Old')
  })

  it('opens the option listbox on click and commits on Enter', () => {
    const onCommit = vi.fn()
    render(
      <SelectCell
        property={property}
        value={null}
        onCommit={onCommit}
        ariaLabel="Status"
      />,
    )
    fireEvent.click(screen.getByRole('button', { name: 'Status' }))
    const input = screen.getByRole('combobox', { name: 'Status' })
    fireEvent.keyDown(input, { key: 'Enter' })
    expect(onCommit).toHaveBeenCalledWith('Open')
  })

  it('filters options by search input', () => {
    render(
      <SelectCell
        property={property}
        value={null}
        onCommit={vi.fn()}
        ariaLabel="Status"
        alwaysEditing
      />,
    )
    const input = screen.getByRole('combobox', { name: 'Status' })
    fireEvent.change(input, { target: { value: 'don' } })
    const listbox = screen.getByRole('listbox', { name: 'Status options' })
    expect(listbox).toHaveTextContent('Done')
    expect(listbox).not.toHaveTextContent('Open')
  })

  it('backspace on empty input with a stored value clears the cell', () => {
    const onCommit = vi.fn()
    render(
      <SelectCell
        property={property}
        value="Open"
        onCommit={onCommit}
        ariaLabel="Status"
        alwaysEditing
      />,
    )
    const input = screen.getByRole('combobox', { name: 'Status' })
    fireEvent.keyDown(input, { key: 'Backspace' })
    expect(onCommit).toHaveBeenCalledWith(null)
  })

  it('passes axe-core in read mode', async () => {
    render(
      <main>
        <SelectCell
          property={property}
          value="Open"
          onCommit={vi.fn()}
          ariaLabel="Status"
        />
      </main>,
    )
    const results = await axe.run({
      include: [['body']],
      exclude: [['[data-base-ui-focus-guard]']],
    } as unknown as string)
    expect(results.violations).toEqual([])
  })

  it('passes axe-core with the listbox open', async () => {
    render(
      <main>
        <SelectCell
          property={property}
          value={null}
          onCommit={vi.fn()}
          ariaLabel="Status"
          alwaysEditing
        />
      </main>,
    )
    const results: { violations: unknown[] } = await (
      axe.run as unknown as (
        ctx: unknown,
        opts: unknown,
      ) => Promise<{ violations: unknown[] }>
    )(
      {
        include: [['body']],
        exclude: [['[data-base-ui-focus-guard]']],
      },
      // Disable the `region` landmark rule because the listbox is
      // portaled into `document.body` (Bug E fix — escapes the
      // table's overflow clip), which puts it outside the test
      // harness's `<main>` landmark.
      { rules: { region: { enabled: false } } },
    )
    expect(results.violations).toEqual([])
  })
})
