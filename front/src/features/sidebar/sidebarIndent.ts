/**
 * Shared indentation rules of the sidebar, VS Code explorer style.
 *
 * Level 0 is the section header (and the standalone rows: Home,
 * Calendar, Trash). Everything a section contains sits one step in,
 * behind a thin vertical guide drawn under the header's chevron. The
 * page tree nests further, one step and one guide per level.
 */

/** Section header row: chevron, icon, uppercase title. */
export const SECTION_HEADER_CLASS =
  'flex items-center gap-1 rounded-md px-2 py-1 text-xs font-semibold uppercase tracking-wide text-muted-foreground'

/**
 * Body of a section. The guide (`border-l`) lands under the centre of
 * the header chevron: 8px of header padding + half of the 12px icon.
 */
export const SECTION_BODY_CLASS = 'ml-[13px] mt-0.5 border-l border-sidebar-border pl-0.5'

/**
 * Page tree geometry, as CSS variables set on the tree root so a coarse
 * pointer (phone drawer) can shrink the step without JS:
 *   --tree-step  indentation added per nesting level;
 *   --tree-guide x of a guide, relative to its parent row's padding
 *                box: 4px base padding + drag grip + half the chevron.
 */
export const TREE_ROOT_CLASS =
  '[--tree-step:16px] [--tree-guide:32px] pointer-coarse:[--tree-step:12px] pointer-coarse:[--tree-guide:50px]'

/**
 * Deeper levels stop indenting so a deep tree never pushes the title
 * out of a narrow drawer; their guides simply stack on the last one.
 */
export const MAX_TREE_INDENT_DEPTH = 6

export function treeIndent(depth: number, extra = '4px'): string {
  return `calc(var(--tree-step) * ${Math.min(depth, MAX_TREE_INDENT_DEPTH)} + ${extra})`
}
