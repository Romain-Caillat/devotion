import { forwardRef, useCallback, useEffect, useImperativeHandle, useRef } from 'react';
import { Plate, usePlateEditor } from 'platejs/react';
import { MarkdownPlugin } from '@platejs/markdown';
import type { Value } from 'platejs';

import { Editor, EditorContainer } from '@/components/ui/editor';
import { updateBlock } from '@/lib/api';
import { DevotionEditorKit } from './plate-editor-kit';
import { YjsPlugin, buildProviderConfig } from './CollabKit';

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

    // YjsPlugin is disabled in tests (Vitest / jsdom): setting up a real
    // WebSocket handshake under jsdom is brittle and orthogonal to what we
    // test. When collab is enabled we pass an empty value and let
    // `yjs.init()` hydrate from the Y.Doc (seeded with `initialContent` on
    // first connect).
    const collabEnabled = !import.meta.env.VITEST
    const editor = usePlateEditor({
      plugins: DevotionEditorKit,
      value: collabEnabled
        ? EMPTY_VALUE
        : initialContent && initialContent.length > 0
          ? initialContent
          : EMPTY_VALUE,
    });

    // Set initial saved state
    useEffect(() => {
      lastSavedRef.current = JSON.stringify(initialContent ?? []);
    }, []); // eslint-disable-line react-hooks/exhaustive-deps

    // Initialize YjsPlugin when pageId is ready. This wires the editor to
    // the y-websocket provider pointing at our backend's /api/collab/{pageId}
    // room. The first client to connect seeds the Y.Doc with `initialContent`
    // (loaded via REST getPage); subsequent clients receive the state via
    // standard y-sync protocol handshake.
    //
    // StrictMode note: React 18/19 intentionally double-invokes effects in
    // dev to catch non-idempotent cleanup. We handle this by:
    //   1. Always calling destroy() before init() in case the editor is
    //      already in a connected state from a previous invocation
    //   2. Tracking `active` so that if cleanup fires while init() is still
    //      in-flight, we defer the final destroy() until init() resolves
    useEffect(() => {
      if (!pageId) return
      if (!collabEnabled) return
      let active = true
      let initDone = false

      // Defensive pre-cleanup: if the editor is already connected from a
      // previous StrictMode invocation, destroy() clears the state. Silently
      // swallow errors because the editor may not yet be initialized.
      try {
        editor.getApi(YjsPlugin).yjs.destroy()
      } catch {
        // not yet initialized — fine
      }

      // Configure the provider for THIS specific page before init.
      // We cast because our custom 'websocket' provider type isn't in
      // Plate's narrow DefaultYjsProviderType union.
      editor.setOption(
        YjsPlugin,
        'providers',
        // eslint-disable-next-line @typescript-eslint/no-explicit-any
        [buildProviderConfig(pageId) as any],
      )

      editor
        .getApi(YjsPlugin)
        .yjs.init({
          id: pageId,
          value:
            initialContent && initialContent.length > 0
              ? initialContent
              : EMPTY_VALUE,
          autoSelect: 'end',
        })
        .then(() => {
          initDone = true
          // If the effect was already cleaned up while init() was
          // running, the final cleanup didn't destroy (because initDone
          // was false). Destroy now that init has settled.
          if (!active) {
            try {
              editor.getApi(YjsPlugin).yjs.destroy()
            } catch {
              // ignore
            }
          }
        })
        .catch((err: unknown) => {
          if (active) {
            // eslint-disable-next-line no-console
            console.error('[collab] YjsPlugin init failed:', err)
          }
        })

      return () => {
        active = false
        // Only destroy immediately if init() has already resolved. If it's
        // still in-flight, the .then above will destroy once it settles.
        if (initDone) {
          try {
            editor.getApi(YjsPlugin).yjs.destroy()
          } catch {
            // ignore
          }
        }
      }
      // eslint-disable-next-line react-hooks/exhaustive-deps
    }, [pageId])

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
