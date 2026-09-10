'use client';

import { createPlatePlugin } from 'platejs/react';

import { DatabaseViewElement } from '@/components/ui/database-view-node';

export const DatabaseViewPlugin = createPlatePlugin({
  key: 'database_view',
  node: {
    isElement: true,
    isVoid: true,
    type: 'database_view',
    component: DatabaseViewElement,
  },
});

export const DatabaseViewKit = [DatabaseViewPlugin];
