import { describe, expect, it } from 'vitest'
import { schema } from './schema'
import { prosemirrorToRichText, richTextToProsemirror } from './serialization'
import type { RichTextRun } from '@/lib/types'

describe('serialization', () => {
  it('empty doc produces empty array', () => {
    const doc = schema.node('doc', null, [schema.node('paragraph')])
    const result = prosemirrorToRichText(doc)
    expect(result).toEqual([])
  })

  it('null/undefined input produces empty doc', () => {
    const doc = richTextToProsemirror(null, schema)
    expect(doc.childCount).toBe(1)
    expect(doc.firstChild?.type.name).toBe('paragraph')

    const doc2 = richTextToProsemirror(undefined, schema)
    expect(doc2.childCount).toBe(1)

    const doc3 = richTextToProsemirror([], schema)
    expect(doc3.childCount).toBe(1)
  })

  it('round-trips plain text', () => {
    const richText: RichTextRun[] = [
      { type: 'text', text: 'Hello world', marks: [] },
    ]
    const doc = richTextToProsemirror(richText, schema)
    const result = prosemirrorToRichText(doc)
    expect(result).toEqual(richText)
  })

  it('round-trips bold mark', () => {
    const richText: RichTextRun[] = [
      { type: 'text', text: 'bold text', marks: [{ type: 'bold' }] },
    ]
    const doc = richTextToProsemirror(richText, schema)
    const result = prosemirrorToRichText(doc)
    expect(result).toEqual(richText)
  })

  it('round-trips italic mark', () => {
    const richText: RichTextRun[] = [
      { type: 'text', text: 'italic text', marks: [{ type: 'italic' }] },
    ]
    const doc = richTextToProsemirror(richText, schema)
    const result = prosemirrorToRichText(doc)
    expect(result).toEqual(richText)
  })

  it('round-trips code mark', () => {
    const richText: RichTextRun[] = [
      { type: 'text', text: 'code text', marks: [{ type: 'code' }] },
    ]
    const doc = richTextToProsemirror(richText, schema)
    const result = prosemirrorToRichText(doc)
    expect(result).toEqual(richText)
  })

  it('round-trips link mark with href', () => {
    const richText: RichTextRun[] = [
      {
        type: 'text',
        text: 'link',
        marks: [{ type: 'link', attrs: { href: 'https://example.com' } }],
      },
    ]
    const doc = richTextToProsemirror(richText, schema)
    const result = prosemirrorToRichText(doc)
    expect(result).toEqual(richText)
  })

  it('round-trips multiple marks on same text', () => {
    const richText: RichTextRun[] = [
      {
        type: 'text',
        text: 'bold and italic',
        marks: [{ type: 'bold' }, { type: 'italic' }],
      },
    ]
    const doc = richTextToProsemirror(richText, schema)
    const result = prosemirrorToRichText(doc)
    expect(result).toEqual(richText)
  })

  it('round-trips mixed text runs', () => {
    const richText: RichTextRun[] = [
      { type: 'text', text: 'Hello ', marks: [] },
      { type: 'text', text: 'bold', marks: [{ type: 'bold' }] },
      { type: 'text', text: ' world', marks: [] },
    ]
    const doc = richTextToProsemirror(richText, schema)
    const result = prosemirrorToRichText(doc)
    expect(result).toEqual(richText)
  })

  it('round-trips multiple paragraphs', () => {
    const richText: RichTextRun[] = [
      { type: 'text', text: 'First paragraph', marks: [] },
      { type: 'paragraph_break' },
      { type: 'text', text: 'Second paragraph', marks: [] },
    ]
    const doc = richTextToProsemirror(richText, schema)
    expect(doc.childCount).toBe(2)
    const result = prosemirrorToRichText(doc)
    expect(result).toEqual(richText)
  })
})
