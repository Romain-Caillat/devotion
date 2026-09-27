import { describe, expect, it, vi } from 'vitest'
import { fireEvent, render, screen, waitFor } from '@testing-library/react'
import { Plate, PlateContent, usePlateEditor } from 'platejs/react'

import { unfurlUrl } from '@/lib/api'

import { BookmarkKit } from './bookmark-kit'

vi.mock('@/lib/api', () => ({ unfurlUrl: vi.fn() }))

const filled = {
  type: 'bookmark',
  url: 'https://example.com/',
  title: 'Example',
  children: [{ text: '' }],
}

function Harness({ node }: { node: Record<string, unknown> }) {
  const editor = usePlateEditor({ plugins: BookmarkKit, value: [node as never] })
  return (
    <Plate editor={editor}>
      <PlateContent />
    </Plate>
  )
}

describe('bookmark card', () => {
  it('has no hidden Reload link: its actions live in the card menu', async () => {
    const writeText = vi.fn().mockResolvedValue(undefined)
    Object.assign(navigator, { clipboard: { writeText } })

    render(<Harness node={filled} />)
    expect(screen.queryByRole('button', { name: /reload/i })).toBeNull()

    const card = screen.getByRole('link', { name: /Example/ })
    fireEvent.contextMenu(card)
    expect(await screen.findByRole('menuitem', { name: 'Open in new tab' })).toBeInTheDocument()
    fireEvent.click(screen.getByRole('menuitem', { name: 'Copy link' }))
    expect(writeText).toHaveBeenCalledWith('https://example.com/')
  })

  it('opens the card menu from the keyboard; Reload fetches again', async () => {
    vi.mocked(unfurlUrl).mockResolvedValue({ url: 'https://example.com/', title: 'Example 2' } as never)
    render(<Harness node={filled} />)
    const card = screen.getByRole('link', { name: /Example/ })
    card.focus()
    fireEvent.keyDown(card, { key: 'F10', shiftKey: true })
    fireEvent.click(await screen.findByRole('menuitem', { name: 'Reload metadata' }))
    await waitFor(() => expect(unfurlUrl).toHaveBeenCalledWith('https://example.com/'))
  })

  it('shows Retry on touch and on keyboard focus in the error state', () => {
    render(<Harness node={{ ...filled, title: undefined, errorMessage: 'Boom' }} />)
    expect(screen.getByRole('button', { name: 'Retry' })).toHaveClass(
      'pointer-coarse:opacity-100',
      'focus-visible:opacity-100'
    )
  })
})
