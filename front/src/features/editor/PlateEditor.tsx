import { forwardRef, useCallback, useEffect, useImperativeHandle, useRef } from 'react';
import { Plate, usePlateEditor } from 'platejs/react';
import { MarkdownPlugin } from '@platejs/markdown';
import type { Value } from 'platejs';

import { Editor, EditorContainer } from '@/components/ui/editor';
import { updateBlock } from '@/lib/api';
import { DevotionEditorKit } from './plate-editor-kit';

const AUTOSAVE_DELAY = 500;

const EMPTY_VALUE: Value = [
  { type: 'p', children: [{ text: '' }] },
];

export interface PlateEditorHandle {
  serializeMarkdown: () => string
  serializeHtml: () => string
  replaceWithMarkdown: (markdown: string) => void
  replaceWithHtml: (html: string) => void
}

interface PlateEditorProps {
  pageId: string;
  initialContent?: Value;
}

export const PlateEditor = forwardRef<PlateEditorHandle, PlateEditorProps>(
  function PlateEditor({ pageId, initialContent }, ref) {
    const saveTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
    const lastSavedRef = useRef<string>('');

    const editor = usePlateEditor({
      plugins: DevotionEditorKit,
      value: initialContent && initialContent.length > 0 ? initialContent : EMPTY_VALUE,
    });

    // Set initial saved state
    useEffect(() => {
      lastSavedRef.current = JSON.stringify(initialContent ?? []);
    }, []); // eslint-disable-line react-hooks/exhaustive-deps

    useImperativeHandle(ref, () => ({
      serializeMarkdown: () => {
        try {
          return editor.getApi(MarkdownPlugin).markdown.serialize()
        } catch {
          return ''
        }
      },
      serializeHtml: () => {
        // Build HTML from current value by walking nodes — simpler than Plate's html serializer
        // which requires extra setup. This is a lightweight fallback.
        return valueToHtml(editor.children as Value)
      },
      replaceWithMarkdown: (markdown: string) => {
        try {
          const nodes = editor.getApi(MarkdownPlugin).markdown.deserialize(markdown)
          editor.tf.reset()
          editor.tf.insertNodes(nodes, { at: [0] })
        } catch {
          // swallow — UI shows toast at call site
        }
      },
      replaceWithHtml: (html: string) => {
        const nodes = htmlToValue(html)
        editor.tf.reset()
        editor.tf.insertNodes(nodes, { at: [0] })
      },
    }))

    const handleChange = useCallback(
      ({ value }: { value: Value }) => {
        const serialized = JSON.stringify(value);
        if (serialized === lastSavedRef.current) return;

        if (saveTimerRef.current) clearTimeout(saveTimerRef.current);
        saveTimerRef.current = setTimeout(() => {
          updateBlock(pageId, { content: value })
            .then(() => {
              lastSavedRef.current = serialized;
            })
            .catch(() => {});
        }, AUTOSAVE_DELAY);
      },
      [pageId],
    );

    // Cleanup timer on unmount
    useEffect(() => {
      return () => {
        if (saveTimerRef.current) clearTimeout(saveTimerRef.current);
      };
    }, []);

    return (
      <Plate editor={editor} onChange={handleChange}>
        <EditorContainer>
          <Editor variant="default" aria-label="Page content editor" />
        </EditorContainer>
      </Plate>
    );
  },
);

// Minimal HTML serialization — handles paragraphs, headings, lists, code, quotes
function valueToHtml(value: Value): string {
  return value
    .map((node) => nodeToHtml(node as { type?: string; children?: { text?: string }[] }))
    .join('\n')
}

function nodeToHtml(node: { type?: string; children?: unknown[] }): string {
  const children = (node.children ?? [])
    .map((c) => {
      const child = c as { text?: string; bold?: boolean; italic?: boolean; code?: boolean }
      if (typeof child.text === 'string') {
        let text = escapeHtml(child.text)
        if (child.bold) text = `<strong>${text}</strong>`
        if (child.italic) text = `<em>${text}</em>`
        if (child.code) text = `<code>${text}</code>`
        return text
      }
      return nodeToHtml(c as { type?: string; children?: unknown[] })
    })
    .join('')
  switch (node.type) {
    case 'h1':
      return `<h1>${children}</h1>`
    case 'h2':
      return `<h2>${children}</h2>`
    case 'h3':
      return `<h3>${children}</h3>`
    case 'blockquote':
      return `<blockquote>${children}</blockquote>`
    case 'code_block':
      return `<pre><code>${children}</code></pre>`
    case 'ul':
      return `<ul>${children}</ul>`
    case 'ol':
      return `<ol>${children}</ol>`
    case 'li':
      return `<li>${children}</li>`
    case 'hr':
      return '<hr>'
    case 'p':
    default:
      return `<p>${children}</p>`
  }
}

function escapeHtml(s: string): string {
  return s
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;')
    .replace(/'/g, '&#39;')
}

// Minimal HTML → Slate nodes (paragraph-only fallback)
function htmlToValue(html: string): Value {
  const doc = new DOMParser().parseFromString(html, 'text/html')
  const body = doc.body
  const nodes: Value = []
  body.childNodes.forEach((child) => {
    const slateNode = elementToSlateNode(child)
    if (slateNode) nodes.push(slateNode)
  })
  return nodes.length > 0 ? nodes : EMPTY_VALUE
}

function elementToSlateNode(node: Node): { type: string; children: { text: string }[] } | null {
  if (node.nodeType === Node.TEXT_NODE) {
    const text = node.textContent || ''
    if (text.trim() === '') return null
    return { type: 'p', children: [{ text }] }
  }
  if (node.nodeType !== Node.ELEMENT_NODE) return null
  const el = node as HTMLElement
  const text = el.textContent || ''
  const tag = el.tagName.toLowerCase()
  switch (tag) {
    case 'h1':
      return { type: 'h1', children: [{ text }] }
    case 'h2':
      return { type: 'h2', children: [{ text }] }
    case 'h3':
      return { type: 'h3', children: [{ text }] }
    case 'blockquote':
      return { type: 'blockquote', children: [{ text }] }
    case 'pre':
      return { type: 'code_block', children: [{ text }] }
    case 'p':
    default:
      return { type: 'p', children: [{ text }] }
  }
}
