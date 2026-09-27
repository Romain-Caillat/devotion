import { render, screen } from '@testing-library/react'
import { describe, it, expect } from 'vitest'
import { PlaceholderCell } from './PlaceholderCell'

describe('PlaceholderCell', () => {
  it('renders the value as plain text', () => {
    render(
      <PlaceholderCell propertyType="select" value="pending" ariaLabel="Status cell" />,
    )
    const cell = screen.getByLabelText('Status cell')
    expect(cell).toHaveTextContent('pending')
  })

  it('renders a dash when no value is present', () => {
    const { container } = render(
      <PlaceholderCell propertyType="select" value={undefined} ariaLabel="Status cell" />,
    )
    expect(container.textContent).toContain('—')
  })

  it('joins multi-select arrays with commas', () => {
    render(
      <PlaceholderCell
        propertyType="multi-select"
        value={['red', 'blue']}
        ariaLabel="Tags"
      />,
    )
    expect(screen.getByLabelText('Tags')).toHaveTextContent('red, blue')
  })

  it('says in a tooltip that the type cannot be edited yet', () => {
    // Story 2.10 — `relation` is no longer a placeholder type
    // (RelationCell ships); switched to `multi-select` which is the
    // next deferred type.
    render(
      <PlaceholderCell
        propertyType="multi-select"
        value={['red']}
        ariaLabel="Tags"
      />,
    )
    const cell = screen.getByLabelText('Tags')
    expect(cell).toHaveAttribute(
      'title',
      'The Multi-select editor is not available yet.',
    )
  })
})
