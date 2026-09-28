import { render, screen } from '@testing-library/react'
import { describe, it, expect, vi } from 'vitest'
import { MemoryRouter } from 'react-router'
import { CellRenderer } from './CellRenderer'
import { i18n } from '@/i18n'
import type { Property } from '@/lib/types'

// Story 2.10 — RelationCell mounts via the dispatch and pulls API.
vi.mock('@/lib/api', () => ({
  searchCollectionEntries: vi.fn().mockResolvedValue([]),
  createEntry: vi.fn(),
}))

const TARGET_COLLECTION_ID = '11111111-1111-1111-1111-111111111111'
const SOURCE_COLLECTION_ID = '22222222-2222-2222-2222-222222222222'
const SOURCE_ENTRY_ID = '33333333-3333-3333-3333-333333333333'

function withRouter(ui: React.ReactElement) {
  return <MemoryRouter>{ui}</MemoryRouter>
}

describe('CellRenderer Story 2.10 dispatch', () => {
  // Code-review-driven test (AC13): explicit assertion that
  // `t === 'relation'` dispatches to RelationCell, not the deferred
  // PlaceholderCell. PlaceholderCell.test.tsx switched the placeholder-
  // tooltip case to `multi-select`, but the positive Relation dispatch
  // needs its own test gate.

  it('dispatches relation type to RelationCell when source ids are provided', () => {
    const property: Property = {
      name: 'Owner',
      type: 'relation',
      targetCollectionId: TARGET_COLLECTION_ID,
    }
    render(
      withRouter(
        <CellRenderer
          property={property}
          value={null}
          onCommit={vi.fn()}
          ariaLabel="Owner"
          sourceEntryId={SOURCE_ENTRY_ID}
          sourceCollectionId={SOURCE_COLLECTION_ID}
        />,
      ),
    )
    // RelationCell renders a button (read-mode chip / picker trigger).
    // PlaceholderCell would render a div with `title=...`.
    const trigger = screen.getByRole('button', { name: 'Owner' })
    expect(trigger).toBeInTheDocument()
    expect(trigger.tagName).toBe('BUTTON')
  })

  it('falls back to PlaceholderCell when targetCollectionId is missing', () => {
    const property: Property = {
      name: 'BrokenRel',
      type: 'relation',
      // schema corruption: missing targetCollectionId
    }
    render(
      withRouter(
        <CellRenderer
          property={property}
          value="some-uuid"
          onCommit={vi.fn()}
          ariaLabel="BrokenRel"
          sourceEntryId={SOURCE_ENTRY_ID}
          sourceCollectionId={SOURCE_COLLECTION_ID}
        />,
      ),
    )
    // Defensive fallback: cell renders read-only with the future-editor tooltip.
    const cell = screen.getByLabelText('BrokenRel')
    expect(cell).toHaveAttribute('title')
  })

  it('falls back to PlaceholderCell when sourceEntryId / sourceCollectionId are not threaded through', () => {
    // Mirrors EntryPropertiesHeader / InlineNewRow / FilterPopover call
    // sites that don't pass the source ids — the cell stays read-only
    // rather than crashing.
    const property: Property = {
      name: 'Owner',
      type: 'relation',
      targetCollectionId: TARGET_COLLECTION_ID,
    }
    render(
      withRouter(
        <CellRenderer
          property={property}
          value={null}
          onCommit={vi.fn()}
          ariaLabel="Owner"
          // sourceEntryId / sourceCollectionId omitted on purpose
        />,
      ),
    )
    const cell = screen.getByLabelText('Owner')
    expect(cell).toHaveAttribute('title')
  })
})

describe('CellRenderer computed columns', () => {
  it('renders a formula value read-only, with no editor to open', () => {
    const property: Property = { name: 'Total', type: 'formula', formula: '1' }
    render(
      <CellRenderer property={property} value={1250.5} onCommit={vi.fn()} ariaLabel="Total" />,
    )
    expect(screen.getByLabelText('Total')).toHaveTextContent((1250.5).toLocaleString())
    expect(screen.queryByRole('button')).toBeNull()
    expect(screen.queryByRole('textbox')).toBeNull()
  })

  it('says why a computation failed instead of showing a value', () => {
    const property: Property = { name: 'Left', type: 'rollup' }
    render(
      <CellRenderer
        property={property}
        value={{
          error: 'the linked database has no column "Done"',
          code: 'COMPUTE_ROLLUP_MISSING_COLUMN',
          params: { column: 'Done' },
        }}
        onCommit={vi.fn()}
        ariaLabel="Left"
      />,
    )
    const cell = screen.getByLabelText(/Left: error/)
    expect(cell).toHaveTextContent('Error')
    expect(cell).toHaveAttribute('title', 'The linked database has no column “Done”.')
  })

  it('reads a French reason in French, and an unknown failure as a generic one', async () => {
    await i18n.changeLanguage('fr')
    const property: Property = { name: 'Total', type: 'formula' }
    const { rerender } = render(
      <CellRenderer
        property={property}
        value={{ error: "'abc' is not a number", code: 'COMPUTE_NOT_A_NUMBER', params: { value: 'abc' } }}
        onCommit={vi.fn()}
        ariaLabel="Total"
      />,
    )
    expect(screen.getByLabelText(/Total : erreur/)).toHaveAttribute('title', "« abc » n'est pas un nombre.")
    rerender(
      <CellRenderer property={property} value={{ error: 'boom' }} onCommit={vi.fn()} ariaLabel="Total" />,
    )
    expect(screen.getByLabelText(/Total : erreur/)).toHaveAttribute(
      'title',
      "La formule n'a pas pu être calculée pour cette entrée.",
    )
  })
})
