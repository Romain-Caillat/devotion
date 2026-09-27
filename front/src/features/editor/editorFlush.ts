/**
 * `editor/embed-editable-pages` — how to store an editor's body now,
 * found from the editor itself.
 *
 * Slash commands raise window events that carry the editor they were
 * typed in, which may be an embedded page's editor rather than the
 * page's own. The handler must flush THAT editor (a database marker
 * must be stored before its collection is shown), so each page editor
 * registers its flush here.
 */
const flushers = new WeakMap<object, () => Promise<void>>();

export function registerEditorFlush(editor: object, flush: () => Promise<void>): () => void {
  flushers.set(editor, flush);
  return () => {
    if (flushers.get(editor) === flush) flushers.delete(editor);
  };
}

export function flushEditor(editor: object | null | undefined): Promise<void> {
  if (!editor) return Promise.resolve();
  return flushers.get(editor)?.() ?? Promise.resolve();
}
