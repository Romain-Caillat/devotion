import type { Node, Schema } from 'prosemirror-model'
import type { RichTextRun } from '@/lib/types'

/**
 * Convert a ProseMirror doc node to our rich_text JSON format.
 * Each paragraph is serialized, with paragraph_break markers between them.
 */
export function prosemirrorToRichText(doc: Node): RichTextRun[] {
  const result: RichTextRun[] = []

  doc.forEach((paragraph, _offset, index) => {
    if (index > 0) {
      result.push({ type: 'paragraph_break' })
    }
    paragraph.forEach((textNode) => {
      const marks = textNode.marks.map((m) => {
        if (m.type.name === 'link') {
          return { type: m.type.name, attrs: { href: m.attrs.href as string } }
        }
        return { type: m.type.name }
      })
      result.push({
        type: 'text',
        text: textNode.text ?? '',
        marks,
      })
    })
  })

  return result
}

/**
 * Convert our rich_text JSON format back to a ProseMirror doc node.
 */
export function richTextToProsemirror(
  richText: RichTextRun[] | null | undefined,
  schema: Schema,
): Node {
  if (!richText || richText.length === 0) {
    return schema.node('doc', null, [schema.node('paragraph')])
  }

  const paragraphs: Node[] = []
  let currentInlines: Node[] = []

  for (const run of richText) {
    if (run.type === 'paragraph_break') {
      paragraphs.push(
        schema.node(
          'paragraph',
          null,
          currentInlines.length > 0 ? currentInlines : undefined,
        ),
      )
      currentInlines = []
      continue
    }

    if (run.type === 'text' && run.text) {
      const marks = (run.marks ?? [])
        .filter((m) => m.type in schema.marks)
        .map((m) => schema.marks[m.type].create(m.attrs))
      currentInlines.push(schema.text(run.text, marks))
    }
  }

  // Push last paragraph only if it has content or no paragraphs exist yet
  if (currentInlines.length > 0 || paragraphs.length === 0) {
    paragraphs.push(
      schema.node(
        'paragraph',
        null,
        currentInlines.length > 0 ? currentInlines : undefined,
      ),
    )
  }

  return schema.node('doc', null, paragraphs)
}
