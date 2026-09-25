import { describe, it, expect } from 'vitest'
import type { TElement, Value } from 'platejs'
import { createPlateEditor } from 'platejs/react'
import { SlashInputPlugin, SlashPlugin } from '@platejs/slash-command/react'

import { openInsertMenuBelow } from './insert-menu'

const setup = (value: Value) =>
  createPlateEditor({ plugins: [SlashPlugin, SlashInputPlugin], value })

const hasSlashInput = (node: TElement) =>
  node.children.some((c) => (c as TElement).type === 'slash_input')

describe('openInsertMenuBelow', () => {
  it('opens the menu on a new line below a non-empty block', () => {
    const editor = setup([
      { type: 'h1', children: [{ text: 'Title' }] },
      { type: 'p', children: [{ text: 'After' }] },
    ])
    openInsertMenuBelow(editor, editor.children[0] as TElement)

    const types = editor.children.map((n) => n.type)
    expect(types).toEqual(['h1', 'p', 'p'])
    expect((editor.children[0] as TElement).children).toEqual([{ text: 'Title' }])
    expect(hasSlashInput(editor.children[1] as TElement)).toBe(true)
    expect((editor.children[2] as TElement).children).toEqual([{ text: 'After' }])
  })

  it('reuses an empty paragraph instead of adding another blank line', () => {
    const editor = setup([{ type: 'p', children: [{ text: '' }] }])
    openInsertMenuBelow(editor, editor.children[0] as TElement)

    expect(editor.children).toHaveLength(1)
    expect(hasSlashInput(editor.children[0] as TElement)).toBe(true)
  })

  it('does not reuse an empty list item', () => {
    const editor = setup([
      { type: 'p', listStyleType: 'disc', indent: 1, children: [{ text: '' }] },
    ])
    openInsertMenuBelow(editor, editor.children[0] as TElement)

    expect(editor.children).toHaveLength(2)
    expect(hasSlashInput(editor.children[0] as TElement)).toBe(false)
    expect(hasSlashInput(editor.children[1] as TElement)).toBe(true)
  })
})
