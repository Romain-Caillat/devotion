'use client';

import * as React from 'react';

import { AIChatPlugin } from '@platejs/ai/react';
import {
  BLOCK_CONTEXT_MENU_ID,
  BlockMenuPlugin,
  BlockSelectionPlugin,
} from '@platejs/selection/react';
import { KEYS } from 'platejs';
import {
  useEditorPlugin,
  useEditorReadOnly,
  usePluginOption,
} from 'platejs/react';

import {
  ContextMenu,
  ContextMenuContent,
  ContextMenuGroup,
  ContextMenuItem,
  ContextMenuSub,
  ContextMenuSubContent,
  ContextMenuSubTrigger,
  ContextMenuTrigger,
} from '@/components/ui/context-menu';
import { toast } from 'sonner';
import { useParams } from 'react-router';
import { useTranslation } from 'react-i18next';
import { LinkedViewPlugin } from '@/components/editor/plugins/linked-view-kit';
import { publicOrigin } from '@/lib/serverOrigin';
import { fileIdFromUrl } from '@/lib/fileUrls';
import { ProtectAttachedFileDialog } from '@/features/protection/ProtectAttachedFileDialog';
import {
  type ProtectedFileNode,
  attachedReadableFile,
} from '@/features/protection/fileProtection';
import type { PlateEditor } from 'platejs/react';

type Value = 'askAI' | null;

/** Marks the block grip; its value is the block id. */
export const BLOCK_GRIP_ATTR = 'data-block-grip';

/** A `contextmenu` raised by a touch long press (Android), not a mouse. */
export function isTouchContextMenu(event: React.MouseEvent) {
  const native = event.nativeEvent as PointerEvent & {
    sourceCapabilities?: { firesTouchEvents?: boolean };
  };
  return (
    native.pointerType === 'touch' ||
    native.sourceCapabilities?.firesTouchEvents === true
  );
}

function gripOf(target: EventTarget | null) {
  return target instanceof Element
    ? target.closest(`[${BLOCK_GRIP_ATTR}]`)
    : null;
}

/** The block kinds whose upload "Protéger ce fichier…" can protect. */
const PROTECTABLE_FILE_TYPES: string[] = [KEYS.file, KEYS.img];

/**
 * access/enforce-encryption-tiers — the page now holds the protected
 * file in place of the readable one (the server swapped it): make this
 * editor's copy say the same. The node is changed in place, never
 * removed and inserted, so a live document that already received the
 * server's change gets no second node; a node already swapped matches
 * nothing. A link in the text pointing at the readable upload keeps its
 * words and loses its address, as on the server
 * (`file_protection_service::replace_references`): turned into a file
 * block it would land in the middle of the paragraph.
 */
export function swapInProtectedFile(
  editor: PlateEditor,
  oldUrl: string,
  node: ProtectedFileNode
) {
  const fileId = fileIdFromUrl(oldUrl);
  if (!fileId) return;
  const found = Array.from(
    editor.api.nodes({
      at: [],
      match: (n) => {
        const url = (n as { url?: unknown }).url;
        return typeof url === 'string' && fileIdFromUrl(url) === fileId;
      },
    }),
    ([n, path]) => ({ isLink: (n as { type?: unknown }).type === KEYS.link, path })
  );
  editor.tf.withoutNormalizing(() => {
    // Last first: unwrapping a link moves the paths after it.
    for (const { isLink, path } of found.reverse()) {
      const [current] = editor.api.node(path) ?? [];
      if (!current) continue;
      if (isLink) {
        editor.tf.unwrapNodes({ at: path });
        continue;
      }
      const stale = Object.keys(current).filter(
        (k) => !['children', 'id', 'type'].includes(k)
      );
      if (stale.length > 0) editor.tf.unsetNodes(stale, { at: path });
      editor.tf.setNodes(
        {
          type: node.type,
          url: node.url,
          name: node.name,
          encryption: node.encryption,
          isUpload: true,
        } as never,
        { at: path }
      );
    }
  });
}

export function BlockContextMenu({ children }: { children: React.ReactNode }) {
  const { api, editor } = useEditorPlugin(BlockMenuPlugin);
  const { t } = useTranslation(['editor', 'common']);
  const [value, setValue] = React.useState<Value>(null);
  // Local change: on touch the menu opens with a long press on a block
  // grip only; a long press on the text keeps native selection.
  const touchGrip = React.useRef<{ id: string; x: number; y: number } | null>(
    null
  );
  const readOnly = useEditorReadOnly();
  const openId = usePluginOption(BlockMenuPlugin, 'openId');
  const isOpen = openId === BLOCK_CONTEXT_MENU_ID;
  // The page this body belongs to (an embedded page's own, inside one).
  const { id: routeId } = useParams<{ id: string }>();
  const pageId = usePluginOption(LinkedViewPlugin, 'hostPageId') ?? routeId;
  const { t: tp } = useTranslation('protection');
  // access/enforce-encryption-tiers — "Protéger ce fichier…" on one
  // file block whose upload is still readable.
  const [protecting, setProtecting] = React.useState<{
    url: string;
    name?: unknown;
  } | null>(null);
  const selectedFile = (() => {
    if (!isOpen || readOnly || !pageId) return null;
    const nodes = editor
      .getApi(BlockSelectionPlugin)
      .blockSelection.getNodes();
    if (nodes.length !== 1) return null;
    const [node] = nodes[0] as [
      { type?: string; url?: unknown; name?: unknown; encryption?: unknown },
      unknown,
    ];
    if (!PROTECTABLE_FILE_TYPES.includes(node.type ?? '')) return null;
    return attachedReadableFile(node)
      ? { url: node.url as string, name: node.name }
      : null;
  })();

  const handleCopyBlockLink = React.useCallback(() => {
    const nodes = editor
      .getApi(BlockSelectionPlugin)
      .blockSelection.getNodes();
    if (nodes.length === 0 || !pageId) return;
    // Use the path of the first selected block as a stable anchor reference.
    // Format: /page/:pageId#block-{path-as-hyphens}
    const [, path] = nodes[0];
    const anchor = `block-${path.join('-')}`;
    const url = `${publicOrigin()}/page/${pageId}#${anchor}`;
    navigator.clipboard
      ?.writeText(url)
      .then(() => toast.success(t('blockMenu.linkCopied')))
      .catch(() => toast.error(t('blockMenu.copyFailed'), { duration: Infinity }));
  }, [editor, pageId, t]);

  const handleTurnInto = React.useCallback(
    (type: string) => {
      editor
        .getApi(BlockSelectionPlugin)
        .blockSelection.getNodes()
        .forEach(([node, path]) => {
          if (node[KEYS.listType]) {
            editor.tf.unsetNodes([KEYS.listType, 'indent'], {
              at: path,
            });
          }

          editor.tf.toggleBlock(type, { at: path });
        });
    },
    [editor]
  );

  const handleAlign = React.useCallback(
    (align: 'center' | 'left' | 'right') => {
      editor
        .getTransforms(BlockSelectionPlugin)
        .blockSelection.setNodes({ align });
    },
    [editor]
  );

  return (
    <ContextMenu
      onOpenChange={(open) => {
        if (!open) {
          api.blockMenu.hide();
          return;
        }
        // Base UI's long press skips onContextMenu: select the grip's
        // block and show the menu here.
        const grip = touchGrip.current;
        touchGrip.current = null;
        if (!grip || readOnly || isOpen) return;
        const selectedIds = editor.getOption(
          BlockSelectionPlugin,
          'selectedIds'
        );
        if (!selectedIds?.has(grip.id)) {
          editor.setOption(BlockSelectionPlugin, 'selectedIds', new Set([grip.id]));
        }
        api.blockMenu.show(BLOCK_CONTEXT_MENU_ID, { x: grip.x, y: grip.y });
      }}
      modal={false}
    >
      <ContextMenuTrigger
        // Text keeps the iOS callout; only the grip starts a long press.
        style={{ WebkitTouchCallout: 'default' }}
        onTouchStart={(event) => {
          const grip = gripOf(event.target);
          const touch = event.touches[0];
          if (!grip || !touch) {
            touchGrip.current = null;
            event.preventBaseUIHandler();
            return;
          }
          touchGrip.current = {
            id: grip.getAttribute(BLOCK_GRIP_ATTR)!,
            x: touch.clientX,
            y: touch.clientY,
          };
        }}
        // The long press fires while the finger is down: a tap leaves no grip.
        onTouchEnd={() => {
          touchGrip.current = null;
        }}
        onTouchCancel={() => {
          touchGrip.current = null;
        }}
        onContextMenu={(event) => {
                    if (isTouchContextMenu(event) && !gripOf(event.target)) {
                      // Native long-press menu on the text; stopping here
                      // also keeps Base UI's document listener away.
                      event.preventBaseUIHandler();
                      event.stopPropagation();
                      return;
                    }
                    const dataset = (event.target as HTMLElement).dataset;
                    const disabled =
                      dataset?.slateEditor === 'true' ||
                      readOnly ||
                      dataset?.plateOpenContextMenu === 'false';

                    if (disabled) return event.preventDefault();

                    setTimeout(() => {
                      api.blockMenu.show(BLOCK_CONTEXT_MENU_ID, {
                        x: event.clientX,
                        y: event.clientY,
                      });
                    }, 0);
                  }} render={<div className="w-full" />}>{children}</ContextMenuTrigger>
      {isOpen && (
        <ContextMenuContent
          className="w-64"
          onCloseAutoFocus={(e) => {
            e.preventDefault();
            editor.getApi(BlockSelectionPlugin).blockSelection.focus();

            if (value === 'askAI') {
              editor.getApi(AIChatPlugin).aiChat.show();
            }

            setValue(null);
          }}
        >
          <ContextMenuGroup>
            <ContextMenuItem
              onClick={() => {
                setValue('askAI');
              }}
            >
              {t('toolbar.askAi')}
            </ContextMenuItem>
            <ContextMenuItem
              onClick={() => {
                editor
                  .getTransforms(BlockSelectionPlugin)
                  .blockSelection.removeNodes();
                editor.tf.focus();
              }}
            >
              {t('common:actions.delete')}
            </ContextMenuItem>
            <ContextMenuItem
              onClick={() => {
                editor
                  .getTransforms(BlockSelectionPlugin)
                  .blockSelection.duplicate();
              }}
            >
              {t('common:actions.duplicate')}
              {/* <ContextMenuShortcut>⌘ + D</ContextMenuShortcut> */}
            </ContextMenuItem>
            <ContextMenuItem onClick={handleCopyBlockLink}>
              {t('blockMenu.copyLink')}
            </ContextMenuItem>
            {selectedFile && (
              <ContextMenuItem
                onClick={() => setTimeout(() => setProtecting(selectedFile))}
              >
                {tp('file.protectAttached')}
              </ContextMenuItem>
            )}
            <ContextMenuSub>
              <ContextMenuSubTrigger>{t('turnInto.tooltip')}</ContextMenuSubTrigger>
              <ContextMenuSubContent className="w-48">
                <ContextMenuItem onClick={() => handleTurnInto(KEYS.p)}>
                  {t('blockMenu.paragraph')}
                </ContextMenuItem>

                <ContextMenuItem onClick={() => handleTurnInto(KEYS.h1)}>
                  {t('turnInto.items.heading1')}
                </ContextMenuItem>
                <ContextMenuItem onClick={() => handleTurnInto(KEYS.h2)}>
                  {t('turnInto.items.heading2')}
                </ContextMenuItem>
                <ContextMenuItem onClick={() => handleTurnInto(KEYS.h3)}>
                  {t('turnInto.items.heading3')}
                </ContextMenuItem>
                <ContextMenuItem
                  onClick={() => handleTurnInto(KEYS.blockquote)}
                >
                  {t('slash.items.blockquote')}
                </ContextMenuItem>
                <ContextMenuItem
                  onClick={() => handleTurnInto(KEYS.codeDrawing)}
                >
                  {t('turnInto.items.codeDrawing')}
                </ContextMenuItem>
              </ContextMenuSubContent>
            </ContextMenuSub>
          </ContextMenuGroup>

          <ContextMenuGroup>
            <ContextMenuItem
              onClick={() =>
                editor
                  .getTransforms(BlockSelectionPlugin)
                  .blockSelection.setIndent(1)
              }
            >
              {t('blockMenu.indent')}
            </ContextMenuItem>
            <ContextMenuItem
              onClick={() =>
                editor
                  .getTransforms(BlockSelectionPlugin)
                  .blockSelection.setIndent(-1)
              }
            >
              {t('blockMenu.outdent')}
            </ContextMenuItem>
            <ContextMenuSub>
              <ContextMenuSubTrigger>{t('blockMenu.align')}</ContextMenuSubTrigger>
              <ContextMenuSubContent className="w-48">
                <ContextMenuItem onClick={() => handleAlign('left')}>
                  {t('blockMenu.alignLeft')}
                </ContextMenuItem>
                <ContextMenuItem onClick={() => handleAlign('center')}>
                  {t('blockMenu.alignCenter')}
                </ContextMenuItem>
                <ContextMenuItem onClick={() => handleAlign('right')}>
                  {t('blockMenu.alignRight')}
                </ContextMenuItem>
              </ContextMenuSubContent>
            </ContextMenuSub>
          </ContextMenuGroup>
        </ContextMenuContent>
      )}
      {pageId && (
        <ProtectAttachedFileDialog
          open={protecting !== null}
          onOpenChange={(next) => !next && setProtecting(null)}
          pageId={pageId}
          node={protecting}
          onProtected={(node) => {
            if (protecting) swapInProtectedFile(editor, protecting.url, node);
            toast.success(tp('file.attachedDone'));
          }}
        />
      )}
    </ContextMenu>
  );
}
