'use client';

import {
  BoldRules,
  CodeRules,
  HighlightRules,
  ItalicRules,
  MarkComboRules,
  StrikethroughRules,
  SubscriptRules,
  SuperscriptRules,
  UnderlineRules,
} from '@platejs/basic-nodes';
import {
  BoldPlugin,
  CodePlugin,
  HighlightPlugin,
  ItalicPlugin,
  KbdPlugin,
  StrikethroughPlugin,
  SubscriptPlugin,
  SuperscriptPlugin,
  UnderlinePlugin,
} from '@platejs/basic-nodes/react';

import { outsideCodeBlock } from '@/components/editor/plugins/input-rules';
import { CodeLeaf } from '@/components/ui/code-node';
import { HighlightLeaf } from '@/components/ui/highlight-node';
import { KbdLeaf } from '@/components/ui/kbd-node';

export const BasicMarksKit = [
  // `**` is bold and `__` underline (no `__` bold variant), as before
  // Plate 53.
  BoldPlugin.configure({
    inputRules: [
      BoldRules.markdown({ variant: '*', enabled: outsideCodeBlock }),
      MarkComboRules.markdown({
        variant: 'boldItalic',
        enabled: outsideCodeBlock,
      }),
      MarkComboRules.markdown({
        variant: 'boldUnderline',
        enabled: outsideCodeBlock,
      }),
      MarkComboRules.markdown({
        variant: 'boldItalicUnderline',
        enabled: outsideCodeBlock,
      }),
      MarkComboRules.markdown({
        variant: 'italicUnderline',
        enabled: outsideCodeBlock,
      }),
    ],
  }),
  ItalicPlugin.configure({
    inputRules: [
      ItalicRules.markdown({ variant: '*', enabled: outsideCodeBlock }),
      ItalicRules.markdown({ variant: '_', enabled: outsideCodeBlock }),
    ],
  }),
  UnderlinePlugin.configure({
    inputRules: [UnderlineRules.markdown({ enabled: outsideCodeBlock })],
  }),
  CodePlugin.configure({
    inputRules: [CodeRules.markdown({ enabled: outsideCodeBlock })],
    node: { component: CodeLeaf },
    shortcuts: { toggle: { keys: 'mod+e' } },
  }),
  StrikethroughPlugin.configure({
    inputRules: [StrikethroughRules.markdown({ enabled: outsideCodeBlock })],
    shortcuts: { toggle: { keys: 'mod+shift+x' } },
  }),
  SubscriptPlugin.configure({
    inputRules: [SubscriptRules.markdown({ enabled: outsideCodeBlock })],
    shortcuts: { toggle: { keys: 'mod+comma' } },
  }),
  SuperscriptPlugin.configure({
    inputRules: [SuperscriptRules.markdown({ enabled: outsideCodeBlock })],
    shortcuts: { toggle: { keys: 'mod+period' } },
  }),
  HighlightPlugin.configure({
    inputRules: [
      HighlightRules.markdown({ variant: '==', enabled: outsideCodeBlock }),
      HighlightRules.markdown({ variant: '≡', enabled: outsideCodeBlock }),
    ],
    node: { component: HighlightLeaf },
    shortcuts: { toggle: { keys: 'mod+shift+h' } },
  }),
  KbdPlugin.withComponent(KbdLeaf),
];
