import { render, screen } from '@testing-library/react'
import { describe, expect, it } from 'vitest'
import { RoleBadge } from './RoleBadge'

describe('RoleBadge', () => {
  it.each([
    ['viewer', 'Viewer — can view'],
    ['commenter', 'Commenter — can comment'],
    ['editor', 'Editor — can edit'],
    ['admin', 'Admin — can manage'],
    ['owner', 'Owner — can manage'],
  ] as const)('renders friendly label for %s', (relation, label) => {
    render(<RoleBadge relation={relation} />)
    expect(screen.getByTestId('role-badge')).toHaveTextContent(label)
    expect(screen.getByTestId('role-badge')).toHaveAttribute('data-relation', relation)
  })
})
