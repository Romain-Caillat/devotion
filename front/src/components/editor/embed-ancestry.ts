import { createContext, useContext } from 'react';

/**
 * `editor/embed-editable-pages` — which page bodies enclose an editor.
 *
 * Every page editor adds its own page id, so an embedded page knows the
 * chain it sits in: the page open on screen first, then each embedded
 * page down to it. `readOnly` is the surface's own flag (the guest share
 * view): nothing inside it is ever editable, whatever the viewer's role.
 */
export interface EmbedAncestry {
  pageIds: readonly string[];
  readOnly: boolean;
}

export const EmbedAncestryContext = createContext<EmbedAncestry>({ pageIds: [], readOnly: false });

export function useEmbedAncestry(): EmbedAncestry {
  return useContext(EmbedAncestryContext);
}

/**
 * Why an embed at this spot shows a link instead of the page body:
 * - `cycle` — the page is already one of the bodies around it (A in A,
 *   or A in B in A);
 * - `depth` — it sits inside an embedded page already. Only one level
 *   is rendered live: each level opens its own live connection, and a
 *   page two levels down is one click away.
 */
export function embedCut(ancestry: EmbedAncestry, targetId: string): 'cycle' | 'depth' | null {
  if (ancestry.pageIds.includes(targetId)) return 'cycle';
  if (ancestry.pageIds.length > 1) return 'depth';
  return null;
}
