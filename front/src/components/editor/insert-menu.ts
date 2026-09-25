'use client';

import type { PlateEditor } from 'platejs/react';

import { type Path, type TElement, KEYS, PathApi } from 'platejs';

/**
 * Open the insert (slash) menu on a fresh line below `element` — what the
 * "+" button in the block gutter does.
 *
 * An empty plain paragraph is reused instead of stacking a second blank
 * line under it. Otherwise an empty paragraph is inserted right after the
 * block (same parent, so it also works inside columns). The slash input
 * node is then inserted at the caret, which is exactly what typing "/"
 * does, so the menu that opens is the same one.
 */
export function openInsertMenuBelow(editor: PlateEditor, element: TElement) {
  const path = editor.api.findPath(element);
  if (!path) return;

  const paragraphType = editor.getType(KEYS.p);
  const reuse =
    element.type === paragraphType &&
    // A paragraph carrying a list style is a list item: typing the menu
    // there would turn the bullet into the picked block.
    !('listStyleType' in element && element.listStyleType) &&
    editor.api.isEmpty(element);

  let target: Path = path;
  if (!reuse) {
    target = PathApi.next(path);
    editor.tf.insertNodes(
      { type: paragraphType, children: [{ text: '' }] },
      { at: target }
    );
  }

  editor.tf.select(editor.api.start(target)!);
  editor.tf.focus();
  editor.tf.insertNodes(
    { type: editor.getType(KEYS.slashInput), children: [{ text: '' }] },
    { select: true }
  );
}
