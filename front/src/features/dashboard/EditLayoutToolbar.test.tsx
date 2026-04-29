import { describe, expect, it, vi } from 'vitest'
import { fireEvent, render, screen } from '@testing-library/react'
import { EditLayoutToolbar } from './EditLayoutToolbar'

describe('<EditLayoutToolbar>', () => {
  it('renders Done and Cancel buttons + a keyboard hint', () => {
    render(<EditLayoutToolbar saving={false} onSave={() => {}} onCancel={() => {}} />)
    expect(screen.getByRole('button', { name: /done/i })).toBeInTheDocument()
    expect(screen.getByRole('button', { name: /cancel/i })).toBeInTheDocument()
    expect(screen.getByText(/Tab a widget/i)).toBeInTheDocument()
  })

  it('clicking Done calls onSave', () => {
    const onSave = vi.fn()
    render(<EditLayoutToolbar saving={false} onSave={onSave} onCancel={() => {}} />)
    fireEvent.click(screen.getByRole('button', { name: /done/i }))
    expect(onSave).toHaveBeenCalledTimes(1)
  })

  it('clicking Cancel calls onCancel', () => {
    const onCancel = vi.fn()
    render(<EditLayoutToolbar saving={false} onSave={() => {}} onCancel={onCancel} />)
    fireEvent.click(screen.getByRole('button', { name: /cancel/i }))
    expect(onCancel).toHaveBeenCalledTimes(1)
  })

  it('Done button is disabled and aria-busy while saving', () => {
    render(<EditLayoutToolbar saving={true} onSave={() => {}} onCancel={() => {}} />)
    const done = screen.getByRole('button', { name: /done/i })
    expect(done).toBeDisabled()
    expect(done).toHaveAttribute('aria-busy', 'true')
  })

  it('toolbar exposes role="toolbar" with the right aria-label', () => {
    render(<EditLayoutToolbar saving={false} onSave={() => {}} onCancel={() => {}} />)
    expect(screen.getByRole('toolbar', { name: /edit layout controls/i })).toBeInTheDocument()
  })
})
