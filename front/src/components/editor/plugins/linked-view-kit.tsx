'use client';

import { createPlatePlugin } from 'platejs/react';

import { LinkedViewElement } from '@/components/ui/linked-view-node';
import { markPendingCopies, settlePendingCopies } from '@/components/editor/linked-view-copies';

/**
 * `databases/embed-linked-views` — the `linked_view` void node, and the
 * copy rule on this editor's own insertions (see `linked-view-copies`).
 * `hostPageId` is set by the page editor: the page the body belongs to.
 */
export const LinkedViewPlugin = createPlatePlugin({
  key: 'linked_view',
  options: { hostPageId: null as string | null },
  node: {
    isElement: true,
    isVoid: true,
    type: 'linked_view',
    component: LinkedViewElement,
  },
}).overrideEditor(({ editor, getOption, tf: { insertFragment, insertNodes } }) => ({
  transforms: {
    insertFragment(fragment, options) {
      const { nodes, pending } = markPendingCopies(fragment);
      insertFragment(nodes, options);
      if (pending.length > 0) void settlePendingCopies(editor, pending, getOption('hostPageId'));
    },
    insertNodes(nodes, options) {
      const { nodes: marked, pending } = markPendingCopies(nodes);
      insertNodes(marked, options);
      if (pending.length > 0) void settlePendingCopies(editor, pending, getOption('hostPageId'));
    },
  },
}));

export const LinkedViewKit = [LinkedViewPlugin];
