import { render, screen } from '@testing-library/react'
import { MemoryRouter } from 'react-router'
import { describe, expect, it } from 'vitest'
import { AgentSharedList } from './AgentSharedList'

function renderList(shared: Parameters<typeof AgentSharedList>[0]['access']) {
  return render(
    <MemoryRouter>
      <AgentSharedList access={shared} />
    </MemoryRouter>,
  )
}

describe('AgentSharedList', () => {
  it('says where to share when an agent sees nothing', () => {
    renderList({ subjects: [], shared: [] })
    expect(screen.getByTestId('agent-shared-empty-mobile')).toHaveTextContent(
      'Nothing is shared with Claude mobile',
    )
    expect(screen.getByTestId('agent-shared-empty-local')).toBeInTheDocument()
  })

  it('lists what each agent sees, with a link and the role', () => {
    renderList({
      subjects: [],
      shared: [
        { blockId: 'db1', channel: 'mobile', relation: 'editor', title: 'Inbox', blockType: 'collection' },
        { blockId: 'p1', channel: 'local', relation: 'viewer', title: '', blockType: 'page' },
      ],
    })
    expect(screen.getByRole('link', { name: 'Inbox' })).toHaveAttribute('href', '/database/db1')
    expect(screen.getByRole('link', { name: 'Untitled' })).toHaveAttribute('href', '/page/p1')
    expect(screen.queryByTestId('agent-shared-empty-mobile')).not.toBeInTheDocument()
    expect(screen.queryByTestId('agent-shared-empty-local')).not.toBeInTheDocument()
  })
})
