import { describe, expect, it } from 'vitest'
import { render, screen } from '@testing-library/react'
import { Plate, usePlateEditor } from 'platejs/react'

import { discussionPlugin } from '@/components/editor/plugins/discussion-kit'
import { suggestionPlugin } from '@/components/editor/plugins/suggestion-kit'

import { BlockSuggestionCard, type ResolvedSuggestion } from './block-suggestion'

const suggestion = {
  comments: [],
  createdAt: new Date('2026-01-01T00:00:00Z'),
  keyId: 'suggestion_s1',
  suggestionId: 's1',
  text: 'old',
  type: 'remove',
  userId: 'self',
} as unknown as ResolvedSuggestion

function Harness() {
  const editor = usePlateEditor({
    plugins: [discussionPlugin, suggestionPlugin],
    value: [{ type: 'p', children: [{ text: 'old' }] }],
  })
  return (
    <Plate editor={editor}>
      <BlockSuggestionCard idx={0} isLast suggestion={suggestion} />
    </Plate>
  )
}

describe('BlockSuggestionCard', () => {
  it('keeps Accept and Reject mounted without hover, shown on touch and focus', () => {
    render(<Harness />)
    const accept = screen.getByRole('button', { name: 'Accept suggestion' })
    expect(screen.getByRole('button', { name: 'Reject suggestion' })).toBeInTheDocument()
    // No hover in jsdom: the buttons are reachable by Tab, and their row
    // turns visible on a coarse pointer or when focus is inside the card.
    expect(accept.parentElement).toHaveClass(
      'pointer-coarse:opacity-100',
      'group-focus-within/suggestion:opacity-100'
    )
  })
})
