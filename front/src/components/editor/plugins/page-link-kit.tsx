'use client';

import { createPlatePlugin } from 'platejs/react';

import { PageLinkElement } from '@/components/ui/page-link-node';

export const PageLinkPlugin = createPlatePlugin({
  key: 'page_link',
  node: {
    isElement: true,
    isVoid: true,
    type: 'page_link',
    component: PageLinkElement,
  },
});

export const PageLinkKit = [PageLinkPlugin];
