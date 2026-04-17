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

  it('exposes the future-story tooltip via the title attribute', () => {
    render(
      <PlaceholderCell propertyType="relation" value="uuid" ariaLabel="Owner" />,
    )
    const cell = screen.getByLabelText('Owner')
    expect(cell).toHaveAttribute(
      'title',
      expect.stringContaining('Story 2.10'),
    )
  })
})
