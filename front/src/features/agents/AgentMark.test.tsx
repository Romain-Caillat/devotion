import { render, screen } from '@testing-library/react'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { getAgentAccess } from '@/lib/api'
import { AgentMark } from './AgentMark'
import { resetAgentAccess } from './agentAccess'

vi.mock('@/lib/api', () => ({ getAgentAccess: vi.fn() }))

describe('AgentMark', () => {
  beforeEach(() => {
    resetAgentAccess()
    vi.mocked(getAgentAccess).mockResolvedValue({
      subjects: [],
      shared: [
        { blockId: 'trip', channel: 'local', relation: 'viewer', title: 'Trip', blockType: 'page' },
        { blockId: 'inbox', channel: 'local', relation: 'editor', title: 'Inbox', blockType: 'page' },
        { blockId: 'inbox', channel: 'mobile', relation: 'editor', title: 'Inbox', blockType: 'page' },
      ],
    })
  })

  it('marks what is shared directly with Claude, and nothing else', async () => {
    render(
      <>
        <AgentMark id="trip" />
        <AgentMark id="inbox" />
        <AgentMark id="private" />
      </>,
    )
    expect(await screen.findByRole('img', { name: 'Shared with Claude' })).toBeInTheDocument()
    expect(screen.getByRole('img', { name: 'Shared with Claude and Claude mobile' })).toBeInTheDocument()
    expect(screen.getAllByRole('img')).toHaveLength(2)
  })

  it('shows nothing when the list cannot be read', async () => {
    vi.mocked(getAgentAccess).mockRejectedValue(new Error('offline'))
    const { container } = render(<AgentMark id="trip" />)
    await Promise.resolve()
    expect(container).toBeEmptyDOMElement()
  })
})
