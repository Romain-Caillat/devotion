import { describe, expect, it } from 'vitest'
import { useState } from 'react'
import { fireEvent, render, screen, waitFor } from '@testing-library/react'
import type { PlateEditor } from 'platejs/react'
import { Plate, usePlateEditor } from 'platejs/react'

import { CommentKit } from '@/components/editor/plugins/comment-kit'
import { discussionPlugin, type TDiscussion } from '@/components/editor/plugins/discussion-kit'

import { Comment, type TComment } from './comment'

const mine: TComment = {
  id: 'c1',
  contentRich: [{ type: 'p', children: [{ text: 'First note' }] }],
  createdAt: new Date('2026-01-01T00:00:00Z'),
  discussionId: 'd1',
  isEdited: false,
  userId: 'self',
}
const theirs: TComment = { ...mine, id: 'c2', userId: 'other', contentRich: [{ type: 'p', children: [{ text: 'Reply' }] }] }

let editor: PlateEditor

function Harness({ comment, index = 0, length = 2 }: { comment: TComment; index?: number; length?: number }) {
  const [editingId, setEditingId] = useState<string | null>(null)
  const discussions: TDiscussion[] = [
    { id: 'd1', comments: [mine, theirs], createdAt: new Date(), isResolved: false, userId: 'self' },
  ]
  editor = usePlateEditor({
    plugins: [
      ...CommentKit,
      discussionPlugin.configure({
        options: {
          currentUserId: 'self',
          discussions,
          users: {
            self: { id: 'self', avatarUrl: '', name: 'Me' },
            other: { id: 'other', avatarUrl: '', name: 'Them' },
          },
        },
      }),
    ],
    value: [{ type: 'p', children: [{ text: 'doc' }] }],
  })
  return (
    <Plate editor={editor}>
      <Comment
        comment={comment}
        discussionLength={length}
        editingId={editingId}
        index={index}
        setEditingId={setEditingId}
      />
    </Plate>
  )
}

const discussions = () => editor.getOption(discussionPlugin, 'discussions')

describe('Comment', () => {
  it('has no hover "..." button; Resolve stays in the page, shown on focus and touch', () => {
    render(<Harness comment={mine} />)
    expect(screen.queryByRole('button', { name: /more/i })).toBeNull()
    const resolve = screen.getByRole('button', { name: 'Resolve' })
    expect(resolve.parentElement).toHaveClass(
      'group-focus-within/comment:opacity-100',
      'pointer-coarse:opacity-100'
    )
  })

  it('opens Edit / Delete / Resolve on right-click and resolves', async () => {
    render(<Harness comment={mine} />)
    fireEvent.contextMenu(screen.getByText('First note'))
    expect(await screen.findByRole('menuitem', { name: 'Edit comment' })).toBeInTheDocument()
    expect(screen.getByRole('menuitem', { name: 'Delete comment' })).toBeInTheDocument()
    fireEvent.click(screen.getByRole('menuitem', { name: 'Resolve' }))
    expect(discussions()[0].isResolved).toBe(true)
  })

  it('is focusable and opens with Shift+F10; Delete removes the comment', async () => {
    const { container } = render(<Harness comment={mine} />)
    const item = container.querySelector<HTMLElement>('[tabindex="0"]')!
    item.focus()
    fireEvent.keyDown(item, { key: 'F10', shiftKey: true })
    fireEvent.click(await screen.findByRole('menuitem', { name: 'Delete comment' }))
    expect(discussions()[0].comments.map((c) => c.id)).toEqual(['c2'])
  })

  it('switches to editing from the menu, then offers no custom menu', async () => {
    render(<Harness comment={mine} />)
    fireEvent.contextMenu(screen.getByText('First note'))
    fireEvent.click(await screen.findByRole('menuitem', { name: 'Edit comment' }))
    await waitFor(() => expect(screen.queryByRole('menu')).toBeNull())
    fireEvent.contextMenu(screen.getByText('First note'))
    expect(screen.queryByRole('menu')).toBeNull()
  })

  it("offers no menu on someone else's comment", () => {
    render(<Harness comment={theirs} index={1} />)
    fireEvent.contextMenu(screen.getByText('Reply'))
    expect(screen.queryByRole('menu')).toBeNull()
    expect(screen.queryByRole('button', { name: 'Resolve' })).toBeNull()
  })
})
