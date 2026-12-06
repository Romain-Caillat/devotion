import { describe, it, expect } from 'vitest'
import type { TElement, Value } from 'platejs'
import { createPlateEditor } from 'platejs/react'

import { AutoformatKit } from './autoformat-kit'
import { BasicBlocksKit } from './basic-blocks-kit'
import { BasicMarksKit } from './basic-marks-kit'
import { CodeBlockKit } from './code-block-kit'
import { ListKit } from './list-kit'

// Plate 53 moved the markdown shortcuts from `@platejs/autoformat` to
// each plugin's `inputRules`. These type the shortcuts the old
// autoformat kit handled, one character at a time like a keyboard.

const setup = (value: Value) =>
  createPlateEditor({
    plugins: [
      ...BasicBlocksKit,
      ...BasicMarksKit,
      ...ListKit,
      ...CodeBlockKit,
      ...AutoformatKit,
    ],
    value,
  })

const p = (text = ''): TElement => ({ type: 'p', children: [{ text }] })

const typeIn = (editor: ReturnType<typeof setup>, text: string) => {
  for (const ch of text) editor.tf.insertText(ch)
}

const typed = (text: string, value: Value = [p()]) => {
  const editor = setup(value)
  editor.tf.select(editor.api.end([0]))
  typeIn(editor, text)
  return editor
}

describe('markdown shortcuts (Plate 53 input rules)', () => {
  it('turns `# ` into a heading and `> ` into a quote', () => {
    expect(typed('# Titre').children[0]).toMatchObject({
      type: 'h1',
      children: [{ text: 'Titre' }],
    })
    expect(typed('> cite').children[0]).toMatchObject({ type: 'blockquote' })
  })

  it('applies marks: `**` bold, `__` underline, `*` italic', () => {
    const leaf = (text: string) =>
      (typed(text).children[0] as TElement).children.find((n) => n.text === 'x')

    expect(leaf('**x**')).toMatchObject({ bold: true })
    expect(leaf('__x__')).toMatchObject({ underline: true })
    expect(leaf('__x__')).not.toHaveProperty('bold')
    expect(leaf('*x*')).toMatchObject({ italic: true })
  })

  it('starts bulleted, ordered and to-do lists', () => {
    expect(typed('- a').children[0]).toMatchObject({ listStyleType: 'disc' })
    expect(typed('1. a').children[0]).toMatchObject({ listStyleType: 'decimal' })
    expect(typed('[] a').children[0]).toMatchObject({
      listStyleType: 'todo',
      checked: false,
    })
  })

  it('substitutes text: arrows, legal signs, fractions', () => {
    const text = (s: string) =>
      ((typed(s).children[0] as TElement).children[0] as { text: string }).text

    expect(text('a -> b')).toBe('a → b')
    expect(text('(c) 2026')).toBe('© 2026')
    expect(text('1/2 ')).toBe('½ ')
  })

  it('leaves code blocks alone', () => {
    const editor = typed('-> **x** # ', [
      {
        type: 'code_block',
        children: [{ type: 'code_line', children: [{ text: '' }] }],
      },
    ])
    const line = (editor.children[0] as TElement).children[0] as TElement

    expect(line.children).toEqual([{ text: '-> **x** # ' }])
  })
})
