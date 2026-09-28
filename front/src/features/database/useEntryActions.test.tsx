import { describe, expect, it, vi, beforeEach } from 'vitest'
import { act, renderHook } from '@testing-library/react'
import { MemoryRouter } from 'react-router'
import type { ReactNode } from 'react'
import type { Block } from '@/lib/types'
import { ApiError } from '@/lib/api'

const deleteBlock = vi.fn()
const duplicatePage = vi.fn()
vi.mock('@/lib/api', async (importOriginal) => ({
  ApiError: (await importOriginal<typeof import('@/lib/api')>()).ApiError,
  deleteBlock: (id: string) => deleteBlock(id),
  duplicatePage: (id: string) => duplicatePage(id),
}))
const toastError = vi.fn()
vi.mock('sonner', () => ({ toast: { error: (m: string) => toastError(m) } }))

import { useEntryActions } from './useEntryActions'

const entry = { id: 'e1', properties: { title: 'Pay rent' } } as unknown as Block

function setup(readOnly = false) {
  const setEntries = vi.fn()
  const refetchSeq = { current: 0 }
  const refetchEntries = vi.fn().mockResolvedValue(undefined)
  const wrapper = ({ children }: { children: ReactNode }) => <MemoryRouter>{children}</MemoryRouter>
  const { result } = renderHook(
    () => useEntryActions({ readOnly, setEntries, refetchSeqRef: refetchSeq, refetchEntries }),
    { wrapper },
  )
  return { actions: result.current, setEntries, refetchSeq, refetchEntries }
}

beforeEach(() => {
  deleteBlock.mockReset()
  duplicatePage.mockReset()
  toastError.mockReset()
})

describe('useEntryActions', () => {
  it('read-only: Open only', () => {
    const { actions } = setup(true)
    expect(Object.keys(actions)).toEqual(['onOpen'])
  })

  it('Delete trashes the entry, drops it locally and outruns older refetches', async () => {
    deleteBlock.mockResolvedValue(undefined)
    const { actions, setEntries, refetchSeq } = setup()
    await act(async () => actions.onDelete!(entry))
    expect(deleteBlock).toHaveBeenCalledWith('e1')
    expect(refetchSeq.current).toBe(2)
    const update = setEntries.mock.calls[0][0] as (prev: Block[]) => Block[]
    expect(update([entry, { ...entry, id: 'e2' }]).map((e) => e.id)).toEqual(['e2'])
  })

  it('Duplicate refetches; a refusal shows a toast', async () => {
    duplicatePage.mockResolvedValue({ id: 'copy' })
    const { actions, refetchEntries } = setup()
    await act(async () => actions.onDuplicate!(entry))
    expect(duplicatePage).toHaveBeenCalledWith('e1')
    expect(refetchEntries).toHaveBeenCalledTimes(1)

    duplicatePage.mockRejectedValue(
      new ApiError('This page holds a database', 'VALIDATION_ERROR_DUPLICATE_HAS_DATABASE', undefined, 400),
    )
    await act(async () => actions.onDuplicate!(entry))
    expect(toastError).toHaveBeenCalledWith(
      "A page that contains a database cannot be duplicated yet: the copy would share the original's database instead of getting its own.",
    )
    expect(refetchEntries).toHaveBeenCalledTimes(1)
  })
})
