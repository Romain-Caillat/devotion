import { describe, it, expect } from 'vitest'
import { TrailingBlockPlugin, type TElement, type Value } from 'platejs'
import { createPlateEditor } from 'platejs/react'

import { DatabaseViewPlugin } from './plugins/database-view-kit'
import { LeadingEmptyBlockPlugin } from './plugins/leading-empty-block-kit'
import { insertBlockAtCaret } from './transforms'

// Bug report: "when I create a database, it adds a line break I cannot
// delete". The slash menu leaves the caret on the now empty line; the
// database was inserted after it, and at the top of the page Backspace
// on that line did nothing.

const setup = (value: Value) =>
  createPlateEditor({
    plugins: [DatabaseViewPlugin, TrailingBlockPlugin, LeadingEmptyBlockPlugin],
    value,
  })

const db = (): TElement => ({ type: 'database_view', collectionId: 'c1', children: [{ text: '' }] })
const p = (text = ''): TElement => ({ type: 'p', children: [{ text }] })

/** `type` or `type:text`, one per top-level block. */
const shape = (editor: ReturnType<typeof setup>) =>
  editor.children.map((n) => {
    const text = (n.children[0] as { text?: string }).text
    return text ? `${n.type}:${text}` : n.type
  })

describe('inserting a database from the slash menu', () => {
  it('takes the place of the empty line on an empty page', () => {
    const editor = setup([p()])
    editor.tf.select({ path: [0, 0], offset: 0 })
    insertBlockAtCaret(editor, db())

    // Only the trailing paragraph the TrailingBlock rule keeps.
    expect(shape(editor)).toEqual(['database_view', 'p'])
    expect(editor.selection?.anchor.path).toEqual([0, 0])
  })

  it('takes the place of an empty line between two paragraphs', () => {
    const editor = setup([p('before'), p(), p('after')])
    editor.tf.select({ path: [1, 0], offset: 0 })
    insertBlockAtCaret(editor, db())

    expect(shape(editor)).toEqual(['p:before', 'database_view', 'p:after'])
  })

  it('keeps a non-empty line and goes after it', () => {
    const editor = setup([p('text'), p('after')])
    editor.tf.select({ path: [0, 0], offset: 4 })
    insertBlockAtCaret(editor, db())

    expect(shape(editor)).toEqual(['p:text', 'database_view', 'p:after'])
  })
})

describe('an empty line above a database', () => {
  it('Backspace removes it at the top of the page and selects the database', () => {
    const editor = setup([p(), db(), p()])
    editor.tf.select({ path: [0, 0], offset: 0 })
    editor.tf.deleteBackward('character')

    expect(shape(editor)).toEqual(['database_view', 'p'])
    expect(editor.selection?.anchor.path).toEqual([0, 0])
  })

  it('Backspace merges it into the line above elsewhere, keeping the database', () => {
    const editor = setup([p('a'), p(), db(), p()])
    editor.tf.select({ path: [1, 0], offset: 0 })
    editor.tf.deleteBackward('character')

    expect(shape(editor)).toEqual(['p:a', 'database_view', 'p'])
  })

  it('Delete removes it without deleting the database', () => {
    const editor = setup([p(), db(), p()])
    editor.tf.select({ path: [0, 0], offset: 0 })
    editor.tf.deleteForward('character')

    expect(shape(editor)).toEqual(['database_view', 'p'])
  })

  it('Backspace never removes the only line of the document', () => {
    const editor = setup([p()])
    editor.tf.select({ path: [0, 0], offset: 0 })
    editor.tf.deleteBackward('character')

    expect(shape(editor)).toEqual(['p'])
  })

  it('Backspace leaves a non-empty first line alone', () => {
    const editor = setup([p('x'), db(), p()])
    editor.tf.select({ path: [0, 0], offset: 0 })
    editor.tf.deleteBackward('character')

    expect(shape(editor)).toEqual(['p:x', 'database_view', 'p'])
  })
})
