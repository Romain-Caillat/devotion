'use client';

import { BlockPlaceholderPlugin } from 'platejs/react';

export const BlockPlaceholderKit = [
  BlockPlaceholderPlugin.configure({
    options: {
      className:
        'before:absolute before:cursor-text before:text-muted-foreground/80 before:content-[attr(placeholder)]',
      // Filled (and relabelled on a language change) by PlateEditor.
      placeholders: {},
      query: ({ path }) => path.length === 1,
    },
  }),
];
