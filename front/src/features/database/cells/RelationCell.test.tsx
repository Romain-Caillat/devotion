import {
  render,
  screen,
  fireEvent,
  waitFor,
  act,
} from '@testing-library/react'
import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest'
import { MemoryRouter } from 'react-router'
import axe from 'axe-core'
import { RelationCell } from './RelationCell'
import type { Block, Property } from '@/lib/types'

const navigateMock = vi.fn()
vi.mock('react-router', async () => {
  const actual = await vi.importActual<typeof import('react-router')>('react-router')
  return {
    ...actual,
    useNavigate: () => navigateMock,
  }
})

const searchMock = vi.fn()
const createEntryMock = vi.fn()
vi.mock('@/lib/api', () => ({
  searchCollectionEntries: (...args: unknown[]) => searchMock(...args),
  createEntry: (...args: unknown[]) => createEntryMock(...args),
}))

const TARGET_COLLECTION_ID = '11111111-1111-1111-1111-111111111111'
const SOURCE_COLLECTION_ID = '22222222-2222-2222-2222-222222222222'
const SOURCE_ENTRY_ID = '33333333-3333-3333-3333-333333333333'

const property: Property = {
  name: 'Owner',
  type: 'relation',
  targetCollectionId: TARGET_COLLECTION_ID,
}

function block(id: string, title: string | undefined): Block {
  return {
    id,
    type: 'page',
    parentId: TARGET_COLLECTION_ID,
    sortOrder: 0,
    version: 1,
    properties: title !== undefined ? { title } : {},
    alive: true,
    createdBy: null,
    updatedBy: null,
    createdAt: '2026-04-28T00:00:00Z',
    updatedAt: '2026-04-28T00:00:00Z',
  }
}

function withRouter(ui: React.ReactElement) {
  return <MemoryRouter>{ui}</MemoryRouter>
}

beforeEach(() => {
  navigateMock.mockReset()
  searchMock.mockReset()
  createEntryMock.mockReset()
  searchMock.mockResolvedValue([])
  vi.useFakeTimers({ shouldAdvanceTime: true })
})

afterEach(() => {
  vi.useRealTimers()
})

describe('RelationCell', () => {
  it('renders the resolved target as a clickable chip', () => {
    const target = block('t1', 'Alice')
    render(
      withRouter(
        <RelationCell
          property={property}
          value="t1"
          resolvedTarget={target}
          sourceEntryId={SOURCE_ENTRY_ID}
          sourceCollectionId={SOURCE_COLLECTION_ID}
          onCommit={vi.fn()}
          ariaLabel="Owner"
        />,
      ),
    )
    expect(
      screen.getByRole('button', { name: /Relation: Alice/ }),
    ).toBeInTheDocument()
  })

  it('renders an "Unresolved" chip when the target has been deleted', () => {
    render(
      withRouter(
        <RelationCell
          property={property}
          value="missing-id"
          resolvedTarget={null}
          sourceEntryId={SOURCE_ENTRY_ID}
          sourceCollectionId={SOURCE_COLLECTION_ID}
          onCommit={vi.fn()}
          ariaLabel="Owner"
        />,
      ),
    )
    expect(
      screen.getByRole('button', { name: 'Unresolved relation' }),
    ).toBeInTheDocument()
  })

  it('renders a transient placeholder while batched fetch is in flight', () => {
    render(
      withRouter(
        <RelationCell
          property={property}
          value="t1"
          resolvedTarget={undefined}
          sourceEntryId={SOURCE_ENTRY_ID}
          sourceCollectionId={SOURCE_COLLECTION_ID}
          onCommit={vi.fn()}
          ariaLabel="Owner"
        />,
      ),
    )
    // Resolved-undefined branch: aria-label is the generic ariaLabel
    // (no "Unresolved" — that's reserved for resolvedTarget === null).
    expect(screen.getByRole('button', { name: 'Owner' })).toBeInTheDocument()
    expect(screen.queryByText(/Unresolved/i)).not.toBeInTheDocument()
  })

  it('navigates to the target page on chip click', () => {
    const target = block('t1', 'Alice')
    render(
      withRouter(
        <RelationCell
          property={property}
          value="t1"
          resolvedTarget={target}
          sourceEntryId={SOURCE_ENTRY_ID}
          sourceCollectionId={SOURCE_COLLECTION_ID}
          onCommit={vi.fn()}
          ariaLabel="Owner"
        />,
      ),
    )
    fireEvent.click(screen.getByRole('button', { name: /Relation: Alice/ }))
    // Target is a page (parentId = collection), so the route is /page/{id}.
    expect(navigateMock).toHaveBeenCalledWith('/page/t1')
  })

  it('changes the relation with a tap beside its title', async () => {
    render(
      withRouter(
        <RelationCell
          property={property}
          value="t1"
          resolvedTarget={block('t1', 'Alice')}
          sourceEntryId={SOURCE_ENTRY_ID}
          sourceCollectionId={SOURCE_COLLECTION_ID}
          onCommit={vi.fn()}
          ariaLabel="Owner"
        />,
      ),
    )
    fireEvent.click(screen.getByRole('button', { name: 'Change Owner' }))
    expect(await screen.findByRole('combobox', { name: 'Owner' })).toBeInTheDocument()
    expect(navigateMock).not.toHaveBeenCalled()
  })

  it('opens the picker on Space and commits a clicked option', async () => {
    const onCommit = vi.fn()
    searchMock.mockResolvedValue([block('t2', 'Bob'), block('t3', 'Carol')])
    render(
      withRouter(
        <RelationCell
          property={property}
          value="t1"
          resolvedTarget={block('t1', 'Alice')}
          sourceEntryId={SOURCE_ENTRY_ID}
          sourceCollectionId={SOURCE_COLLECTION_ID}
          onCommit={onCommit}
          ariaLabel="Owner"
        />,
      ),
    )
    const chip = screen.getByRole('button', { name: /Relation: Alice/ })
    fireEvent.keyDown(chip, { key: ' ' })
    // Picker opened; flush 150 ms debounce then the resolved promise.
    await act(async () => {
      vi.advanceTimersByTime(160)
    })
    await waitFor(() => expect(searchMock).toHaveBeenCalled())
    const bobOption = await screen.findByRole('option', { name: /Bob/ })
    fireEvent.mouseDown(bobOption)
    expect(onCommit).toHaveBeenCalledWith('t2')
  })

  it('debounces the server search at 150ms — 4 keystrokes → 1 query', async () => {
    render(
      withRouter(
        <RelationCell
          property={property}
          value={null}
          resolvedTarget={undefined}
          sourceEntryId={SOURCE_ENTRY_ID}
          sourceCollectionId={SOURCE_COLLECTION_ID}
          onCommit={vi.fn()}
          ariaLabel="Owner"
          alwaysEditing
        />,
      ),
    )
    // Fast-forward initial open's debounce (an empty-query fetch fires).
    await act(async () => {
      vi.advanceTimersByTime(160)
    })
    await waitFor(() => expect(searchMock).toHaveBeenCalledTimes(1))
    searchMock.mockClear()

    const input = screen.getByRole('combobox', { name: 'Owner' })
    // 4 quick keystrokes within 150 ms — must collapse to 1 fetch.
    fireEvent.change(input, { target: { value: 'A' } })
    await act(async () => {
      vi.advanceTimersByTime(40)
    })
    fireEvent.change(input, { target: { value: 'Al' } })
    await act(async () => {
      vi.advanceTimersByTime(40)
    })
    fireEvent.change(input, { target: { value: 'Ali' } })
    await act(async () => {
      vi.advanceTimersByTime(40)
    })
    fireEvent.change(input, { target: { value: 'Alic' } })
    expect(searchMock).not.toHaveBeenCalled()
    // After the 150 ms quiet period, exactly one fetch fires.
    await act(async () => {
      vi.advanceTimersByTime(160)
    })
    await waitFor(() => expect(searchMock).toHaveBeenCalledTimes(1))
  })

  it('clears the cell on Backspace when the search is empty', async () => {
    const onCommit = vi.fn()
    render(
      withRouter(
        <RelationCell
          property={property}
          value="t1"
          resolvedTarget={block('t1', 'Alice')}
          sourceEntryId={SOURCE_ENTRY_ID}
          sourceCollectionId={SOURCE_COLLECTION_ID}
          onCommit={onCommit}
          ariaLabel="Owner"
        />,
      ),
    )
    fireEvent.keyDown(
      screen.getByRole('button', { name: /Relation: Alice/ }),
      { key: ' ' },
    )
    await act(async () => {
      vi.advanceTimersByTime(160)
    })
    const input = screen.getByRole('combobox', { name: 'Owner' })
    fireEvent.keyDown(input, { key: 'Backspace' })
    expect(onCommit).toHaveBeenCalledWith(null)
  })

  it('passes excludeEntryId to the search when self-relation', async () => {
    // Self-relation: targetCollectionId === sourceCollectionId.
    const selfProp: Property = {
      name: 'Parent task',
      type: 'relation',
      targetCollectionId: SOURCE_COLLECTION_ID,
    }
    render(
      withRouter(
        <RelationCell
          property={selfProp}
          value={null}
          resolvedTarget={undefined}
          sourceEntryId={SOURCE_ENTRY_ID}
          sourceCollectionId={SOURCE_COLLECTION_ID}
          onCommit={vi.fn()}
          ariaLabel="Parent task"
          alwaysEditing
        />,
      ),
    )
    await act(async () => {
      vi.advanceTimersByTime(160)
    })
    await waitFor(() =>
      expect(searchMock).toHaveBeenCalledWith(SOURCE_COLLECTION_ID, '', {
        excludeEntryId: SOURCE_ENTRY_ID,
      }),
    )
  })

  it('inline-creates a new entry from the empty-results state', async () => {
    const onCommit = vi.fn()
    searchMock.mockResolvedValue([])
    createEntryMock.mockResolvedValue(block('new-id', 'Dave'))
    render(
      withRouter(
        <RelationCell
          property={property}
          value={null}
          resolvedTarget={undefined}
          sourceEntryId={SOURCE_ENTRY_ID}
          sourceCollectionId={SOURCE_COLLECTION_ID}
          onCommit={onCommit}
          ariaLabel="Owner"
          alwaysEditing
        />,
      ),
    )
    const input = screen.getByRole('combobox', { name: 'Owner' })
    fireEvent.change(input, { target: { value: 'Dave' } })
    await act(async () => {
      vi.advanceTimersByTime(160)
    })
    const createButton = await screen.findByRole('button', {
      name: /Create new entry: Dave/,
    })
    fireEvent.mouseDown(createButton)
    await waitFor(() => {
      expect(createEntryMock).toHaveBeenCalledWith(TARGET_COLLECTION_ID, {
        title: 'Dave',
      })
      expect(onCommit).toHaveBeenCalledWith('new-id')
    })
  })

  it('the resolved chip passes axe-core a11y checks', async () => {
    const target = block('t1', 'Alice')
    const { container } = render(
      withRouter(
        <RelationCell
          property={property}
          value="t1"
          resolvedTarget={target}
          sourceEntryId={SOURCE_ENTRY_ID}
          sourceCollectionId={SOURCE_COLLECTION_ID}
          onCommit={vi.fn()}
          ariaLabel="Owner"
        />,
      ),
    )
    const results = await axe.run(container)
    expect(results.violations).toEqual([])
  })
})
