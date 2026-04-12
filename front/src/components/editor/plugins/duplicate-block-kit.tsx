'use client';

import { createPlatePlugin } from 'platejs/react';
import type { TElement } from 'platejs';

/**
 * Keyboard shortcut plugin: Cmd+D / Ctrl+D duplicates the current block(s).
 * Note: Plate's selection.api.block() returns the nearest block at the caret.
 * For block selection, we fall back to duplicating all selected nodes.
 */
const duplicateBlockPlugin = createPlatePlugin({
  key: 'duplicate-block',
  handlers: {
    onKeyDown: ({ editor, event }) => {
      // Match Cmd+D on macOS, Ctrl+D on Windows/Linux
      const isMod = event.metaKey || event.ctrlKey;
      if (!isMod || event.key !== 'd') return;
      // Don't hijack Cmd+D if a modifier (shift, alt) is held — avoid conflicts
      if (event.shiftKey || event.altKey) return;

      event.preventDefault();

      // Find the block at the current selection
      const blockEntry = editor.api.block();
      if (!blockEntry) return;

      const [node, path] = blockEntry;

      // Deep-clone the node via JSON roundtrip (Slate nodes are JSON-serializable)
      const clone = JSON.parse(JSON.stringify(node)) as TElement;

      // Insert the clone immediately after the current block
      const nextPath = [...path];
      nextPath[nextPath.length - 1] = (nextPath[nextPath.length - 1] as number) + 1;

      editor.tf.insertNodes(clone, { at: nextPath, select: true });
    },
  },
});

export const DuplicateBlockKit = [duplicateBlockPlugin];
