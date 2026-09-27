'use client';

import * as React from 'react';
import { lazy, Suspense } from 'react';
import type { PlateElementProps } from 'platejs/react';
import type { TElement, Value } from 'platejs';

import { PlateElement, useReadOnly } from 'platejs/react';
import { useTranslation } from 'react-i18next';
import { ChevronDown, ChevronRight, ExternalLink, FileText } from 'lucide-react';

import { ApiError, getEffectiveRoleOnBlock, getPage } from '@/lib/api';
import { apiErrorMessage } from '@/lib/errorMessages';
import { blockContent, blockIcon, effectiveAtLeast, type Block } from '@/lib/types';
import { blockTitle } from '@/lib/utils';
import { useBlockChangeSubscription } from '@/lib/useBlockChangeSubscription';
import { embedCut, useEmbedAncestry } from '@/components/editor/embed-ancestry';
import { ItemMenu, ItemMenuItem, ItemMenuSeparator } from '@/components/ui/item-menu';
import { Skeleton } from '@/components/ui/skeleton';

// Lazy: the page editor imports the editor kit, which imports this node.
const PlateEditor = lazy(() =>
  import('@/features/editor/PlateEditor').then((m) => ({ default: m.PlateEditor })),
);

/**
 * `editor/embed-editable-pages` — the stored node. It keeps the type and
 * field names of the former read-only "synced block" (`synced_block`,
 * `sourcePageId`): page bodies are Yjs documents held by the server, so
 * renaming the node would mean rewriting every stored document; every
 * existing block simply renders as an embedded page now.
 */
export interface TEmbeddedPageElement extends TElement {
  type: 'synced_block';
  sourcePageId: string;
  /** Folded: only the title bar shows (shared with everyone). */
  collapsed?: boolean;
}

type Loaded =
  | { status: 'loading' }
  | { status: 'absent' }
  | { status: 'failed'; message: string }
  | { status: 'ready'; page: Block; canEdit: boolean };

function openPage(pageId: string) {
  window.dispatchEvent(new CustomEvent('devotion:navigate-page', { detail: { pageId } }));
}

/**
 * An embedded page: another page's body shown here and edited in
 * place, through a nested editor bound to THAT page's live document
 * (the same one its own page edits), so changes show both ways at once.
 *
 * - The viewer may edit the target: editable. May only read it:
 *   read-only, refreshed when it changes. May not read it (or it is
 *   deleted): nothing at all, like any unreadable object.
 * - Cycles and a second level show a link instead (`embedCut`).
 * - The title bar carries the block's actions (right-click, long press,
 *   Shift+F10): Open, Collapse/Expand, Change page, Remove.
 */
export function EmbeddedPageElement(props: PlateElementProps<TEmbeddedPageElement>) {
  const { editor, element } = props;
  const { t } = useTranslation(['editor', 'common']);
  const targetId = element.sourcePageId;
  const ancestry = useEmbedAncestry();
  const hostReadOnly = useReadOnly();
  const cut = targetId ? embedCut(ancestry, targetId) : null;

  const [loaded, setLoaded] = React.useState<Loaded>({ status: 'loading' });
  // Bumped when a read-only body must be shown again with new content.
  const [bodyVersion, setBodyVersion] = React.useState(0);
  const [localCollapsed, setLocalCollapsed] = React.useState<boolean | null>(null);
  const [menuOpen, setMenuOpen] = React.useState(false);
  const headerRef = React.useRef<HTMLDivElement>(null);

  const load = React.useCallback(
    async (isCancelled: () => boolean = () => false) => {
      if (!targetId) {
        setLoaded({ status: 'absent' });
        return;
      }
      try {
        const page = await getPage(targetId);
        // The guest surface never edits; elsewhere the server decides.
        const role = ancestry.readOnly
          ? 'none'
          : await getEffectiveRoleOnBlock(targetId).catch(() => 'none' as const);
        if (isCancelled()) return;
        setLoaded({
          status: 'ready',
          page,
          canEdit: !ancestry.readOnly && effectiveAtLeast(role, 'editor'),
        });
      } catch (e) {
        if (isCancelled()) return;
        if (e instanceof ApiError && (e.status === 404 || e.code === 'NOT_FOUND')) {
          setLoaded({ status: 'absent' });
        } else {
          setLoaded({
            status: 'failed',
            message: apiErrorMessage(e, 'editor') ?? t('embeddedPage.loadFailed'),
          });
        }
      }
    },
    [targetId, ancestry.readOnly, t],
  );

  React.useEffect(() => {
    let cancelled = false;
    setLoaded({ status: 'loading' });
    void load(() => cancelled);
    return () => {
      cancelled = true;
    };
  }, [load]);

  // The title bar follows renames; a read-only body follows edits made
  // elsewhere (an editable one is live already).
  const readOnlyBody = loaded.status === 'ready' && !loaded.canEdit;
  useBlockChangeSubscription((event) => {
    if (!targetId || event.id !== targetId) return;
    if (event.eventType === 'DELETE') {
      setLoaded({ status: 'absent' });
      return;
    }
    // Each live save of the target lands here: refetch the page only.
    // The rights stay as they were, so a failed or slow check can never
    // turn a body being typed in into a read-only one.
    void getPage(targetId)
      .then((page) => {
        setLoaded((prev) => (prev.status === 'ready' ? { ...prev, page } : prev));
        if (readOnlyBody) setBodyVersion((v) => v + 1);
      })
      .catch((e) => {
        if (e instanceof ApiError && (e.status === 404 || e.code === 'NOT_FOUND')) {
          setLoaded({ status: 'absent' });
        }
      });
  });

  const collapsed = localCollapsed ?? !!element.collapsed;
  const toggleCollapsed = () => {
    if (hostReadOnly) {
      setLocalCollapsed(!collapsed);
      return;
    }
    const path = editor.api.findPath(element);
    if (path) editor.tf.setNodes({ collapsed: !collapsed } as Partial<TEmbeddedPageElement>, { at: path });
  };

  const remove = () => {
    const path = editor.api.findPath(element);
    if (path) editor.tf.removeNodes({ at: path });
  };

  const changePage = () => {
    const rect = headerRef.current?.getBoundingClientRect();
    window.dispatchEvent(
      new CustomEvent('devotion:link-to-page', {
        detail: {
          editor,
          position: rect ? { top: rect.bottom + 4, left: rect.left } : { top: 200, left: 300 },
          kind: 'embedded_page',
          onPick: (page: Block) => {
            const path = editor.api.findPath(element);
            if (path) editor.tf.setNodes({ sourcePageId: page.id } as Partial<TEmbeddedPageElement>, { at: path });
          },
        },
      }),
    );
  };

  if (loaded.status === 'absent') {
    // Nothing that says a page is there. An editor of this page can
    // still remove the empty spot with the keyboard.
    return (
      <PlateElement {...props} attributes={{ ...props.attributes, contentEditable: false }}>
        <div data-testid="absent-embedded-page" aria-hidden="true" />
        {props.children}
      </PlateElement>
    );
  }

  const page = loaded.status === 'ready' ? loaded.page : null;
  const title = page ? blockTitle(page, t('common:untitled')) : '';
  const icon = page ? blockIcon(page) : null;
  const showBody = !cut && !collapsed && loaded.status === 'ready';

  return (
    <PlateElement {...props} attributes={{ ...props.attributes, contentEditable: false }}>
      <div
        // The nested editor handles its own keys, clipboard and drops;
        // none of them may reach this page's editor or its shortcuts.
        // A click here (title bar buttons included) must not select the
        // block in this page's editor either.
        onClick={(e) => e.stopPropagation()}
        onKeyDown={(e) => e.stopPropagation()}
        onKeyUp={(e) => e.stopPropagation()}
        onCopy={(e) => e.stopPropagation()}
        onCut={(e) => e.stopPropagation()}
        onPaste={(e) => e.stopPropagation()}
        onDrop={(e) => e.stopPropagation()}
        className="my-2 w-full rounded-md border border-border bg-muted/10"
        data-testid="embedded-page"
      >
        <ItemMenu
          open={menuOpen}
          onOpenChange={setMenuOpen}
          render={
            <div
              ref={headerRef}
              tabIndex={0}
              aria-label={t('embeddedPage.titleBar', { title })}
              className="flex items-center gap-1.5 border-b border-border px-2 py-1.5 text-sm outline-none focus-visible:ring-2 focus-visible:ring-ring"
            >
              {loaded.status === 'loading' ? (
                <span role="status" aria-label={t('embeddedPage.loading')} className="flex-1">
                  <Skeleton className="h-4 w-1/3" />
                </span>
              ) : loaded.status === 'failed' ? (
                <span className="flex-1 text-destructive">{loaded.message}</span>
              ) : (
                <>
                  {!cut && (
                    <button
                      type="button"
                      onClick={toggleCollapsed}
                      aria-expanded={!collapsed}
                      aria-label={collapsed ? t('embeddedPage.expand') : t('embeddedPage.collapse')}
                      className="rounded p-0.5 text-muted-foreground hover:bg-muted"
                    >
                      {collapsed ? <ChevronRight size={14} /> : <ChevronDown size={14} />}
                    </button>
                  )}
                  {icon ? (
                    <span aria-hidden="true">{icon}</span>
                  ) : (
                    <FileText size={14} className="shrink-0 text-muted-foreground" aria-hidden="true" />
                  )}
                  <button
                    type="button"
                    onClick={() => openPage(targetId)}
                    className="truncate font-medium hover:underline"
                  >
                    {title}
                  </button>
                  {readOnlyBody && !cut && (
                    <span className="text-xs text-muted-foreground">{t('embeddedPage.readOnly')}</span>
                  )}
                  <button
                    type="button"
                    onClick={() => openPage(targetId)}
                    className="ml-auto flex items-center gap-1 rounded px-1.5 py-0.5 text-xs text-muted-foreground hover:bg-muted"
                  >
                    <ExternalLink size={12} aria-hidden="true" />
                    {t('embeddedPage.open')}
                  </button>
                </>
              )}
            </div>
          }
        >
          <ItemMenuItem onClick={() => openPage(targetId)}>{t('embeddedPage.open')}</ItemMenuItem>
          {!cut && loaded.status === 'ready' && (
            <ItemMenuItem onClick={toggleCollapsed}>
              {collapsed ? t('embeddedPage.expand') : t('embeddedPage.collapse')}
            </ItemMenuItem>
          )}
          {!hostReadOnly && (
            <>
              <ItemMenuSeparator />
              <ItemMenuItem onClick={changePage}>{t('embeddedPage.changePage')}</ItemMenuItem>
              <ItemMenuItem variant="destructive" onClick={remove}>
                {t('embeddedPage.remove')}
              </ItemMenuItem>
            </>
          )}
        </ItemMenu>
        {cut && loaded.status === 'ready' && (
          <p className="px-3 py-2 text-sm text-muted-foreground">
            {cut === 'cycle' ? t('embeddedPage.cycle') : t('embeddedPage.tooDeep')}
          </p>
        )}
        {showBody && page && (
          <div
            role="region"
            aria-label={t('embeddedPage.body', { title })}
            className="max-h-[60vh] overflow-y-auto"
          >
            <Suspense fallback={<Skeleton className="m-3 h-16" />}>
              <PlateEditor
                // A change of rights (or of page) starts a new editor:
                // live editing is set up once, at mount.
                key={`${targetId}:${loaded.canEdit}:${bodyVersion}`}
                pageId={targetId}
                embedded
                readOnly={!loaded.canEdit}
                initialContent={blockContent<Value[number]>(page) as Value | undefined}
              />
            </Suspense>
          </div>
        )}
      </div>
      {props.children}
    </PlateElement>
  );
}
