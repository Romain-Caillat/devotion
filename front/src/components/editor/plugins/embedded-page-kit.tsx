'use client';

import { createPlatePlugin } from 'platejs/react';

import { EmbeddedPageElement } from '@/components/ui/embedded-page-node';

/**
 * `editor/embed-editable-pages` — the embedded page void node. Its
 * stored type stays `synced_block` (see `TEmbeddedPageElement`).
 */
export const EmbeddedPagePlugin = createPlatePlugin({
  key: 'synced_block',
  node: {
    isElement: true,
    isVoid: true,
    type: 'synced_block',
    component: EmbeddedPageElement,
  },
});

export const EmbeddedPageKit = [EmbeddedPagePlugin];
