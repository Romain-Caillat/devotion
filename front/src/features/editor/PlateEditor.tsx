import { forwardRef, useCallback, useEffect, useImperativeHandle, useRef } from 'react';
import { Plate, usePlateEditor } from 'platejs/react';
import { MarkdownPlugin } from '@platejs/markdown';
import type { Value } from 'platejs';

import { Editor, EditorContainer } from '@/components/ui/editor';
import { flush, queueSave, serializeField } from '@/lib/saveQueue';
import { DevotionEditorKit } from './plate-editor-kit';
import { YjsPlugin, buildProviderConfig } from './CollabKit';
import { FileScopeProvider } from '@/lib/fileUrls';

/** Hint on a blank page: the slash menu is the way to every block type. */
const EMPTY_PAGE_PLACEHOLDER = "Type '/' for commands, or just start writing";

const EMPTY_VALUE: Value = [
  { type: 'p', children: [{ text: '' }] },
];

export interface PlateEditorHandle {
  serializeMarkdown: () => string
  serializeHtml: () => string
  replaceWithMarkdown: (markdown: string) => void
  replaceWithHtml: (html: string) => void
  /**
   * Replace the whole body with `value` as an ordinary edit: peers in
   * the live-editing room receive it and it is saved like typing.
   * Used to restore an earlier version of the page.
   */
  replaceWithValue: (value: Value) => void
  /**
   * Forces an immediate save of the current body, bypassing the 500ms
   * autosave debounce. Unmounting already flushes; this is for callers
   * that need the save to have landed before they continue (a
   * `database_view` marker must exist before its collection is shown).
   */
  flushSave: () => Promise<void>
}

interface PlateEditorProps {
  pageId: string;
  initialContent?: Value;
  /**
   * Story 4.4 — render the editor read-only for the guest surface.
   * Suppresses persistence (no autosave / collab init) and sets
   * Plate's `readOnly` so no editing affordance is reachable.
   */
  readOnly?: boolean;
}

export const PlateEditor = forwardRef<PlateEditorHandle, PlateEditorProps>(
  function PlateEditor({ pageId, initialContent, readOnly = false }, ref) {
    const lastSavedRef = useRef<string>('');

    // YjsPlugin is disabled in tests (Vitest / jsdom): setting up a real
    // WebSocket handshake under jsdom is brittle and orthogonal to what we
    // test. When collab is enabled we pass an empty value and let
    // `yjs.init()` hydrate from the Y.Doc (seeded with `initialContent` on
    // first connect).
    // Story 4.4 — collab (and its WS persistence) is disabled on the
    // read-only guest surface: a guest must never open a write channel.
    // The editor hydrates directly from `initialContent` instead.
    const collabEnabled = !import.meta.env.VITEST && !readOnly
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

    // Serialized init/destroy chain for YjsPlugin — avoids races in
    // StrictMode (which double-invokes effects in dev) and on page
    // navigation. Each effect enqueues its init or destroy after any
    // pending operation so they run in strict order, never concurrently.
    //
    // Without serialization, React would:
    //   1. run mount1 effect → init1() starts (async, pending)
    //   2. run mount1 cleanup → destroy() fires while init1 is still
    //      attaching observers → yjs warns about missing listeners
    //   3. run mount2 effect → init2() fires on a half-connected editor
    //      → "Doc already connected" error
    //
    // The chain ensures init1 fully completes before destroy1 starts,
    // and destroy1 fully completes before init2 starts.
    const opChainRef = useRef<Promise<void>>(Promise.resolve())

    useEffect(() => {
      if (!pageId) return
      if (!collabEnabled) return

      // Chain the init after any pending operation on this editor.
      opChainRef.current = opChainRef.current.then(async () => {
        // Configure the provider for THIS specific page. We cast because
        // our custom 'websocket' provider type isn't in Plate's narrow
        // DefaultYjsProviderType union.
        editor.setOption(
          YjsPlugin,
          'providers',
          // eslint-disable-next-line @typescript-eslint/no-explicit-any
          [buildProviderConfig(pageId) as any],
        )

        try {
          await editor.getApi(YjsPlugin).yjs.init({
            id: pageId,
            value:
              initialContent && initialContent.length > 0
                ? initialContent
                : EMPTY_VALUE,
            autoSelect: 'end',
          })
        } catch (err) {
          console.error('[collab] YjsPlugin init failed:', err)
        }
      })

      return () => {
        // Chain the destroy after any pending init so it never fires on
        // a half-initialized editor.
        opChainRef.current = opChainRef.current.then(async () => {
          try {
            editor.getApi(YjsPlugin).yjs.destroy()
          } catch {
            // editor may already be destroyed
          }
        })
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
      replaceWithValue: (value: Value) => {
        // Node operations, not `setValue`: only operations reach the
        // Yjs document and `onChange` (hence the save queue).
        editor.tf.replaceNodes(value.length > 0 ? value : EMPTY_VALUE, {
          at: [],
          children: true,
        })
      },
      flushSave: async () => {
        if (readOnly) return
        const value = editor.children as Value
        if (JSON.stringify(value) !== lastSavedRef.current) {
          queueContent(value)
        }
        await flush(pageId, 'content')
      },
    }))

    // Saves go through the shared queue: its timer outlives this
    // component, so switching pages never drops the last keystrokes.
    const queueContent = useCallback(
      (value: Value) => {
        queueSave(
          {
            blockId: pageId,
            field: 'content',
            value,
            base: serializeField('content', JSON.parse(lastSavedRef.current || '[]')),
          },
          {
            onSaved: (_block, sent) => {
              lastSavedRef.current = JSON.stringify(sent);
            },
          },
        );
      },
      [pageId],
    );

    const handleChange = useCallback(
      ({ value }: { value: Value }) => {
        // Story 4.4 — never persist from the read-only guest surface.
        if (readOnly) return;
        if (JSON.stringify(value) === lastSavedRef.current) return;
        queueContent(value);
      },
      [readOnly, queueContent],
    );

    // Leaving the page sends what is pending right away.
    useEffect(() => {
      return () => {
        void flush(pageId, 'content');
      };
    }, [pageId]);

    return (
      // Uploads in the body are served at addresses signed for this page.
      <FileScopeProvider blockId={pageId}>
      <Plate editor={editor} onChange={handleChange}>
        {/*
          Story 3.1 (AC7): scope layout/paint recalc to the editor
          container so a typing-driven mutation deep in the Plate
          DOM doesn't ripple into siblings (sidebar / breadcrumbs).
          Tailwind v4 has no `contain-*` utility; the inline style is
          intentional. Conservative pair (`layout paint`) avoids the
          focus-traversal pitfalls of `contain: strict` and
          `content-visibility`.
        */}
        <EditorContainer style={{ contain: 'layout paint' }}>
          <Editor
            variant="none"
            className="size-full px-4 pt-4 pb-72 text-base md:px-16"
            aria-label="Page content editor"
            readOnly={readOnly}
            // Shown only while the whole page is empty; on an empty line
            // of a non-empty page BlockPlaceholderKit takes over with the
            // same hint, so the two never stack.
            placeholder={readOnly ? undefined : EMPTY_PAGE_PLACEHOLDER}
          />
        </EditorContainer>
      </Plate>
      </FileScopeProvider>
    );
  },
);

// Minimal HTML serialization — handles paragraphs, headings, lists, code, quotes
//
// KNOWN LIMITATIONS (hand-rolled, intentionally simple):
//
//   Supported:
//     - h1 / h2 / h3 / p / blockquote / hr
//     - ul / ol / li (but not nested lists or custom list styles)
//     - code blocks (plain <pre><code>, no language hint)
//     - text marks: bold, italic, code
//
//   NOT supported (will silently lose content on export → import round-trip):
//     - underline, strikethrough, highlight, font color, font size
//     - links (rendered as plain text)
//     - images / videos / audio / files (entire blocks dropped)
//     - tables, columns, toggles, callouts
//     - equations, ToC, date pickers, mentions, page links
//     - synced blocks, template buttons, bookmark cards
//     - any custom Plate plugin that introduces a new node type
//
// This serializer is good enough for basic "export my notes as HTML"
// but should be replaced with Plate's official html serializer when
// someone needs high-fidelity export. The Markdown export path uses
// @platejs/markdown and does not suffer from this limitation —
// prefer it when you need lossless round-tripping.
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

export function escapeHtml(s: string): string {
  return s
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;')
    .replace(/'/g, '&#39;')
}

// Minimal HTML → Slate nodes (symmetric with valueToHtml above).
//
// KNOWN LIMITATIONS:
//   - Only top-level tags are parsed: h1-h3, p, blockquote, pre.
//   - Lists (ul/ol/li), tables, images, links, and any custom markup
//     are flattened to a <p> with their concatenated text content.
//   - All text marks (bold, italic, etc.) are lost.
//
// This is a best-effort fallback for the PageMenu's "Import HTML"
// feature. Use the Markdown import path instead whenever possible.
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
