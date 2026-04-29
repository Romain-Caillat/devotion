import { render, screen, fireEvent, waitFor } from '@testing-library/react'
import { describe, it, expect, vi, beforeEach } from 'vitest'
import axe from 'axe-core'
import { RelationTargetPicker } from './RelationTargetPicker'
import type { Block } from '@/lib/types'

const listPageTreeMock = vi.fn()
vi.mock('@/lib/api', () => ({
  listPageTree: () => listPageTreeMock(),
}))

function block(id: string, type: 'page' | 'collection', title: string): Block {
  return {
    id,
    type,
    parentId: null,
    sortOrder: 0,
    version: 1,
    properties: { title },
    encryptionTier: 4,
    alive: true,
    createdBy: null,
    updatedBy: null,
    createdAt: '2026-04-28T00:00:00Z',
    updatedAt: '2026-04-28T00:00:00Z',
  }
}

beforeEach(() => {
  listPageTreeMock.mockReset()
  listPageTreeMock.mockResolvedValue([
    block('p1', 'page', 'My note'),
    block('c1', 'collection', 'Persons'),
    block('c2', 'collection', 'Projects'),
  ])
})

describe('RelationTargetPicker', () => {
  it('lists only collection-typed blocks (filters out pages)', async () => {
    render(<RelationTargetPicker value={undefined} onChange={vi.fn()} />)
    fireEvent.click(
      screen.getByRole('button', { name: 'Pick target database' }),
    )
    await waitFor(() => {
      expect(screen.getByRole('option', { name: 'Persons' })).toBeInTheDocument()
      expect(screen.getByRole('option', { name: 'Projects' })).toBeInTheDocument()
    })
    expect(screen.queryByRole('option', { name: 'My note' })).not.toBeInTheDocument()
  })

  it('filters the listbox client-side as the user types', async () => {
    render(<RelationTargetPicker value={undefined} onChange={vi.fn()} />)
    fireEvent.click(
      screen.getByRole('button', { name: 'Pick target database' }),
    )
    await waitFor(() => {
      expect(screen.getByRole('option', { name: 'Persons' })).toBeInTheDocument()
    })
    fireEvent.change(screen.getByRole('textbox', { name: 'Search databases' }), {
      target: { value: 'proj' },
    })
    expect(screen.getByRole('option', { name: 'Projects' })).toBeInTheDocument()
    expect(
      screen.queryByRole('option', { name: 'Persons' }),
    ).not.toBeInTheDocument()
  })

  it('emits onChange with the picked id on click', async () => {
    const onChange = vi.fn()
    render(<RelationTargetPicker value={undefined} onChange={onChange} />)
    fireEvent.click(
      screen.getByRole('button', { name: 'Pick target database' }),
    )
    const opt = await screen.findByRole('option', { name: 'Persons' })
    fireEvent.mouseDown(opt)
    expect(onChange).toHaveBeenCalledWith('c1')
  })

  it('passes axe-core a11y checks (closed state)', async () => {
    const { container } = render(
      <RelationTargetPicker value="c1" onChange={vi.fn()} />,
    )
    const results = await axe.run(container)
    expect(results.violations).toEqual([])
  })
})
