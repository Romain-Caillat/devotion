'use client';

import { KEYS, type TElement } from 'platejs';
import { createPlatePlugin } from 'platejs/react';

/**
 * Backspace on an empty first line removes it.
 *
 * Slate's `deleteBackward` at the very start of the document has nothing
 * to merge into and does nothing, so an empty paragraph sitting above a
 * block (typically a database, a linked view or another void block
 * inserted right below it) could never be removed with the keyboard: the
 * user reported it as "a line break I cannot delete". Notion's behaviour
 * is followed instead: the empty line goes and the caret moves onto the
 * block that follows it.
 *
 * Deliberately narrow: top level only (inside a column or a table cell
 * the first empty paragraph may be the only thing keeping the container
 * valid), a plain paragraph only (an empty list item's Backspace first
 * drops its bullet, handled by the list plugin), and only when another
 * block follows — the last line of the document stays, the trailing
 * block rule needs it to keep the page editable.
 */
export const LeadingEmptyBlockPlugin = createPlatePlugin({
  key: 'leading_empty_block',
}).overrideEditor(({ editor, tf: { deleteBackward } }) => ({
  transforms: {
    deleteBackward(unit) {
      const { selection } = editor;
      if (selection && editor.api.isCollapsed()) {
        const entry = editor.api.block<TElement>();
        if (entry) {
          const [node, path] = entry;
          if (
            path.length === 1 &&
            path[0] === 0 &&
            editor.children.length > 1 &&
            node.type === editor.getType(KEYS.p) &&
            !node[KEYS.listType] &&
            editor.api.isEmpty(node)
          ) {
            editor.tf.withoutNormalizing(() => {
              editor.tf.removeNodes({ at: path });
              // The next block now sits at `path`.
              editor.tf.select(editor.api.start(path)!);
            });
            return;
          }
        }
      }
      deleteBackward(unit);
    },
  },
}));

export const LeadingEmptyBlockKit = [LeadingEmptyBlockPlugin];
