'use client';

import {
  BulletedListRules,
  OrderedListRules,
  TaskListRules,
} from '@platejs/list';
import { ListPlugin } from '@platejs/list/react';
import { KEYS } from 'platejs';

import { outsideCodeBlock } from '@/components/editor/plugins/input-rules';
import { IndentKit } from '@/components/editor/plugins/indent-kit';
import { BlockList } from '@/components/ui/block-list';

export const ListKit = [
  ...IndentKit,
  ListPlugin.configure({
    inputRules: [
      BulletedListRules.markdown({ variant: '-', enabled: outsideCodeBlock }),
      BulletedListRules.markdown({ variant: '*', enabled: outsideCodeBlock }),
      OrderedListRules.markdown({ variant: '.', enabled: outsideCodeBlock }),
      OrderedListRules.markdown({ variant: ')', enabled: outsideCodeBlock }),
      TaskListRules.markdown({ checked: false, enabled: outsideCodeBlock }),
      TaskListRules.markdown({ checked: true, enabled: outsideCodeBlock }),
    ],
    inject: {
      targetPlugins: [
        ...KEYS.heading,
        KEYS.p,
        KEYS.blockquote,
        KEYS.codeBlock,
        KEYS.toggle,
        KEYS.img,
      ],
    },
    render: {
      belowNodes: BlockList,
    },
  }),
];
