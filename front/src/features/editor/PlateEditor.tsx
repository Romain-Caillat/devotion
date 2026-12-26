import { forwardRef, useCallback, useEffect, useId, useImperativeHandle, useMemo, useRef, useState } from 'react';
import { BlockPlaceholderPlugin, Plate, usePlateEditor } from 'platejs/react';
import { KEYS } from 'platejs';
import { useTranslation } from 'react-i18next';
import { MarkdownPlugin } from '@platejs/markdown';
import type { Value } from 'platejs';

import { Editor, EditorContainer } from '@/components/ui/editor';
import { flush, queueSave, serializeField } from '@/lib/saveQueue';
import { DevotionEditorKit, EmbeddedEditorKit } from './plate-editor-kit';
import { registerEditorFlush } from './editorFlush';
import { EmbedAncestryContext, useEmbedAncestry } from '@/components/editor/embed-ancestry';
import { YjsPlugin, createLiveProvider } from './CollabKit';
import { LiveSession, type LiveMode } from './liveSession';
import { contentSaveMode } from '@/lib/liveBody';
import { LinkedViewPlugin } from '@/components/editor/plugins/linked-view-kit';
import { ActionButtonPlugin } from '@/components/editor/plugins/action-button-kit';
import { FileScopeProvider } from '@/lib/fileUrls';
import { useCurrentUser } from '@/lib/auth';
import { useReadingFromVault } from '@/features/offline/VaultVersionMarker';

const EMPTY_VALUE: Value = [
  { type: 'p', children: [{ text: '' }] },
];

export interface PlateEditorHandle {
  serializeMarkdown: () => string
  serializeHtml: () => string
  /** The body replacements wait, while the live document connects,
   *  until the editor holds it: made earlier, they would be overwritten
   *  by the server's copy when it arrives. */
  replaceWithMarkdown: (markdown: string) => Promise<void>
  replaceWithHtml: (html: string) => Promise<void>
  /**
   * Replace the whole body with `value` as an ordinary edit: peers in
   * the live-editing room receive it and it is saved like typing.
   * Used to restore an earlier version of the page.
   */
  replaceWithValue: (value: Value) => Promise<void>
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
  /**
   * editor/embed-editable-pages — this editor shows another page's body
   * inside a page (an embedded page): compact, no block drag and drop,
   * and it never takes the focus by itself.
   */
  embedded?: boolean;
}

export const PlateEditor = forwardRef<PlateEditorHandle, PlateEditorProps>(
  function PlateEditor({ pageId, initialContent, readOnly = false, embedded = false }, ref) {
    const lastSavedRef = useRef<string>('');

    // YjsPlugin is disabled in tests (Vitest / jsdom): setting up a real
    // WebSocket handshake under jsdom is brittle and orthogonal to what we
    // test (`liveSession.test.ts` covers the session on a fake socket).
    // Story 4.4 — collab (and its WS persistence) is disabled on the
    // read-only guest surface: a guest must never open a write channel.
    const collabEnabled = !import.meta.env.VITEST && !readOnly
    // editor/anchor-live-editing-server-side — until the live document
    // is attached the editor shows the body loaded over REST, read-only.
    const [liveMode, setLiveMode] = useState<LiveMode>(collabEnabled ? 'connecting' : 'fallback')
    const saveMode = contentSaveMode({ collab: collabEnabled && liveMode !== 'fallback', readOnly })
    const saveModeRef = useRef(saveMode)
    saveModeRef.current = saveMode
    const sessionRef = useRef<LiveSession | null>(null)
    /** Run `change` once the editor holds the page's live document (at
     *  once when it already does, or when live editing is off). */
    const whenEditable = (change: () => void): Promise<void> => {
      const session = sessionRef.current
      if (!session || session.getMode() !== 'connecting') {
        change()
        return Promise.resolve()
      }
      return session.whenSettled().then(() => {
        if (sessionRef.current === session) change()
      })
    }
    // Each editor has its own id, so what follows the focused editor
    // (toolbars, menus) never mixes a page with a page embedded in it.
    const editorId = `page-${pageId}-${useId()}`
    const editor = usePlateEditor({
      id: editorId,
      plugins: embedded ? EmbeddedEditorKit : DevotionEditorKit,
      value: initialContent && initialContent.length > 0 ? initialContent : EMPTY_VALUE,
    });
    // databases/embed-linked-views — a pasted or duplicated linked view
    // is copied into this page (see `linked-view-copies`).
    useEffect(() => {
      editor.setOption(LinkedViewPlugin, 'hostPageId', pageId)
      // editor/run-action-buttons — the block an action button runs from.
      editor.setOption(ActionButtonPlugin, 'hostPageId', pageId)
    }, [editor, pageId])

    // The empty-line hint is a plugin option, set once at creation:
    // relabel it whenever the language changes.
    const { t, i18n } = useTranslation('editor');
    useEffect(() => {
      editor.setOption(BlockPlaceholderPlugin, 'placeholders', {
        [KEYS.p]: t('placeholder.emptyLine'),
      });
    }, [editor, t, i18n.language]);

    // Set initial saved state
    useEffect(() => {
      lastSavedRef.current = JSON.stringify(initialContent ?? []);
    }, []); // eslint-disable-line react-hooks/exhaustive-deps

    // Others see this caret under the account's name, never a word in
    // one language. No name (the original owner): no label at all, and
    // never the email, which a share-link reader must not learn.
    const me = useCurrentUser();
    useEffect(() => {
      const { awareness } = editor.getOptions(YjsPlugin)
      awareness?.setLocalStateField('data', me?.name ? { name: me.name } : {})
    }, [editor, me?.name])

    // The live session is created and torn down in strict order, even
    // under StrictMode's double effects: `destroy` detaches the editor
    // only if the session attached it, and an attach that finishes
    // after `destroy` undoes itself.
    useEffect(() => {
      if (!pageId || !collabEnabled) return
      const { ydoc, awareness } = editor.getOptions(YjsPlugin)
      const session = new LiveSession({
        pageId,
        doc: ydoc!,
        createProvider: (callbacks) => createLiveProvider(pageId, ydoc!, awareness!, callbacks),
        attach: async (provider) => {
          // eslint-disable-next-line @typescript-eslint/no-explicit-any
          editor.setOption(YjsPlugin, 'providers', [provider as any])
          try {
            // The document already holds the server's state: no seeding
            // (`value: null`), no second connection (`autoConnect`).
            await editor.getApi(YjsPlugin).yjs.init({
              id: pageId,
              autoConnect: false,
              value: null,
              // An embedded page must not pull the caret into itself.
              autoSelect: embedded ? undefined : 'end',
            })
          } catch (err) {
            console.error('[collab] YjsPlugin init failed:', err)
          }
        },
        detach: () => {
          try {
            editor.getApi(YjsPlugin).yjs.destroy()
          } catch {
            // editor may already be destroyed
          }
        },
        onModeChange: (mode) => {
          // Now, not at the next render: a change made right after
          // (a restore waiting for the connection) must go the new way.
          saveModeRef.current = contentSaveMode({ collab: mode !== 'fallback', readOnly })
          setLiveMode(mode)
        },
      })
      sessionRef.current = session
      session.start()
      return () => {
        session.destroy()
        if (sessionRef.current === session) sessionRef.current = null
      }
      // eslint-disable-next-line react-hooks/exhaustive-deps
    }, [pageId])

    const flushSave = async () => {
      if (saveModeRef.current === 'none') return
      const session = sessionRef.current
      if (session && (await session.whenSettled()) === 'live') {
        // Offline, the edits are kept locally and sent later.
        await session.flush()
        return
      }
      const value = editor.children as Value
      if (JSON.stringify(value) !== lastSavedRef.current) {
        queueContent(value)
      }
      await flush(pageId, 'content')
    }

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
      replaceWithMarkdown: (markdown: string) =>
        whenEditable(() => {
          // Read first: a file that cannot be read throws to the caller
          // and leaves the page as it was.
          const nodes = editor.getApi(MarkdownPlugin).markdown.deserialize(markdown)
          editor.tf.reset()
          editor.tf.insertNodes(nodes, { at: [0] })
        }),
      replaceWithHtml: (html: string) =>
        whenEditable(() => {
          const nodes = htmlToValue(html)
          editor.tf.reset()
          editor.tf.insertNodes(nodes, { at: [0] })
        }),
      replaceWithValue: (value: Value) =>
        whenEditable(() => {
          // Node operations, not `setValue`: only operations reach the
          // Yjs document and `onChange` (hence the save queue).
          editor.tf.replaceNodes(value.length > 0 ? value : EMPTY_VALUE, {
            at: [],
            children: true,
          })
        }),
      flushSave,
    }))

    // Slash commands find this editor's flush from the editor itself
    // (it may be an embedded page's, see `editorFlush`).
    const flushSaveRef = useRef(flushSave)
    flushSaveRef.current = flushSave
    useEffect(() => registerEditorFlush(editor, () => flushSaveRef.current()), [editor])

    // The pages around this body, for the embedded pages inside it.
    const ancestry = useEmbedAncestry()
    const ancestryValue = useMemo(
      () => ({
        pageIds: [...ancestry.pageIds, pageId],
        readOnly: embedded ? ancestry.readOnly : readOnly,
      }),
      [ancestry, pageId, embedded, readOnly],
    )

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
        // Live: the body travels as Yjs updates, never through REST.
        if (saveModeRef.current !== 'queue') return;
        if (JSON.stringify(value) === lastSavedRef.current) return;
        queueContent(value);
      },
      [queueContent],
    );

    // Leaving the page sends what is pending right away (REST autosave;
    // a live session stores its own on the way out).
    useEffect(() => {
      return () => {
        void flush(pageId, 'content');
      };
    }, [pageId]);

    const connecting = collabEnabled && liveMode === 'connecting';
    // platform/work-offline — owner decision "corps d'une page": without
    // the server, a body is editable only from a copy this device holds
    // (the live session attached to it); a page never opened here stays
    // read-only, since its text could not be merged character by
    // character later.
    const readingFromVault = useReadingFromVault();
    const offlineReadOnly = collabEnabled && liveMode === 'fallback' && readingFromVault;

    return (
      // Uploads in the body are served at addresses signed for this page.
      <EmbedAncestryContext.Provider value={ancestryValue}>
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
          {connecting && (
            <p role="status" className={embedded ? 'px-3 pt-2 text-xs text-muted-foreground' : 'px-4 pt-4 text-xs text-muted-foreground md:px-16'}>
              {t('plateEditor.connecting')}
            </p>
          )}
          {offlineReadOnly && (
            <p role="status" className={embedded ? 'px-3 pt-2 text-xs text-muted-foreground' : 'px-4 pt-4 text-xs text-muted-foreground md:px-16'}>
              {t('plateEditor.offlineReadOnly')}
            </p>
          )}
          <Editor
            variant="none"
            className={embedded ? 'size-full px-3 py-2 text-base' : 'size-full px-4 pt-4 pb-72 text-base md:px-16'}
            aria-label={t('plateEditor.ariaLabel')}
            aria-busy={connecting || undefined}
            readOnly={readOnly || connecting || offlineReadOnly}
            // Shown only while the whole page is empty; on an empty line
            // of a non-empty page BlockPlaceholderKit takes over with the
            // same hint, so the two never stack.
            placeholder={readOnly || connecting || offlineReadOnly ? undefined : t('placeholder.emptyPage')}
          />
        </EditorContainer>
      </Plate>
      </FileScopeProvider>
      </EmbedAncestryContext.Provider>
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
