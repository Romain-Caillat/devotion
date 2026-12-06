import type { SlateEditor } from 'platejs';

import { KEYS } from 'platejs';

/**
 * `enabled` guard for every input rule: markdown shortcuts and text
 * substitutions never fire inside a code block (the `query` every
 * autoformat rule carried before Plate 53).
 */
export const outsideCodeBlock = ({ editor }: { editor: SlateEditor }) =>
  !editor.api.some({
    match: { type: editor.getType(KEYS.codeBlock) },
  });
