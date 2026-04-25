import { useState } from 'react'
import { render, screen, fireEvent } from '@testing-library/react'
import { describe, it, expect, vi } from 'vitest'
import axe from 'axe-core'
import { SelectOptionsEditor } from './SelectOptionsEditor'
import type { SelectOption } from '@/lib/types'

function Harness({
  initial = [],
  onValidityChange,
}: {
  initial?: SelectOption[]
  onValidityChange?: (hasErrors: boolean) => void
}) {
  const [value, setValue] = useState<SelectOption[]>(initial)
  return (
    <SelectOptionsEditor
      value={value}
      onChange={setValue}
      onValidityChange={onValidityChange}
      propertyName="Status"
    />
  )
}

describe('SelectOptionsEditor', () => {
  it('shows an empty-state hint when no options are declared', () => {
    render(<Harness />)
    expect(screen.getByText(/No options yet/i)).toBeInTheDocument()
  })

  it('adds a new option on + Add option click', () => {
    render(<Harness />)
    fireEvent.click(screen.getByRole('button', { name: /Add option/i }))
    expect(screen.getByRole('textbox', { name: /Option 1 name/i })).toBeInTheDocument()
  })

  it('renames an option via the input', () => {
    render(<Harness />)
    fireEvent.click(screen.getByRole('button', { name: /Add option/i }))
    const input = screen.getByRole('textbox', { name: /Option 1 name/i })
    fireEvent.change(input, { target: { value: 'Open' } })
    expect((input as HTMLInputElement).value).toBe('Open')
  })

  it('flags duplicate names case-insensitively', () => {
    const validity = vi.fn()
    render(<Harness onValidityChange={validity} />)
    fireEvent.click(screen.getByRole('button', { name: /Add option/i }))
    fireEvent.change(screen.getByRole('textbox', { name: /Option 1 name/i }), {
      target: { value: 'Open' },
    })
    fireEvent.click(screen.getByRole('button', { name: /Add option/i }))
    fireEvent.change(screen.getByRole('textbox', { name: /Option 2 name/i }), {
      target: { value: 'OPEN' },
    })
    expect(screen.getAllByRole('alert')[0]).toHaveTextContent(/Duplicate name/i)
    expect(validity).toHaveBeenLastCalledWith(true)
  })

  it('removes an option via the × button', () => {
    render(<Harness />)
    fireEvent.click(screen.getByRole('button', { name: /Add option/i }))
    fireEvent.change(screen.getByRole('textbox', { name: /Option 1 name/i }), {
      target: { value: 'Open' },
    })
    fireEvent.click(screen.getByRole('button', { name: /Remove option 1/i }))
    expect(screen.queryByRole('textbox', { name: /Option 1 name/i })).not.toBeInTheDocument()
  })

  it('moves an option down via the ↓ button', () => {
    render(<Harness />)
    fireEvent.click(screen.getByRole('button', { name: /Add option/i }))
    fireEvent.change(screen.getByRole('textbox', { name: /Option 1 name/i }), {
      target: { value: 'Open' },
    })
    fireEvent.click(screen.getByRole('button', { name: /Add option/i }))
    fireEvent.change(screen.getByRole('textbox', { name: /Option 2 name/i }), {
      target: { value: 'Done' },
    })
    fireEvent.click(screen.getByRole('button', { name: /Move option 1 down/i }))
    const inputs = screen.getAllByRole('textbox')
    expect((inputs[0] as HTMLInputElement).value).toBe('Done')
    expect((inputs[1] as HTMLInputElement).value).toBe('Open')
  })

  it('Enter on the last row appends a new row (Task 11.1 keyboard)', () => {
    render(<Harness />)
    fireEvent.click(screen.getByRole('button', { name: /Add option/i }))
    const first = screen.getByRole('textbox', { name: /Option 1 name/i })
    fireEvent.change(first, { target: { value: 'Open' } })
    fireEvent.keyDown(first, { key: 'Enter' })
    expect(screen.getByRole('textbox', { name: /Option 2 name/i })).toBeInTheDocument()
  })

  it('passes axe-core with two options rendered (Task 11.1)', async () => {
    const initial: SelectOption[] = [
      { id: 'a', name: 'Open', color: 'blue' },
      { id: 'b', name: 'Done', color: 'green' },
    ]
    render(
      <main>
        <Harness initial={initial} />
      </main>,
    )
    const results = await axe.run({
      include: [['body']],
      exclude: [['[data-base-ui-focus-guard]']],
    } as unknown as string)
    expect(results.violations).toEqual([])
  })
})
