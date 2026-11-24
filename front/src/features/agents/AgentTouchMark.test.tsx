import { render, screen } from '@testing-library/react'
import { MemoryRouter } from 'react-router'
import { describe, expect, it, vi } from 'vitest'
import { getAgentTouch } from '@/lib/api'
import { AgentTouchMark } from './AgentTouchMark'

vi.mock('@/lib/api', () => ({ getAgentTouch: vi.fn() }))

describe('AgentTouchMark', () => {
  it('says which agent made the block', async () => {
    vi.mocked(getAgentTouch).mockResolvedValue({
      tokenId: 'tok',
      agent: 'Claude Code',
      taskId: 't',
      kind: 'created',
      at: new Date().toISOString(),
    })
    render(
      <MemoryRouter>
        <AgentTouchMark blockId="db" />
      </MemoryRouter>,
    )
    expect(await screen.findByText('Created by Claude Code')).toBeInTheDocument()
  })

  it('shows nothing for a block no agent touched', async () => {
    vi.mocked(getAgentTouch).mockResolvedValue(null)
    const { container } = render(
      <MemoryRouter>
        <AgentTouchMark blockId="mine" />
      </MemoryRouter>,
    )
    await Promise.resolve()
    expect(container).toBeEmptyDOMElement()
  })
})
