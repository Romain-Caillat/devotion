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

export function BlockContextMenu({ children }: { children: React.ReactNode }) {
  const { api, editor } = useEditorPlugin(BlockMenuPlugin);
  const [value, setValue] = React.useState<Value>(null);
  // Local change: on touch the menu opens with a long press on a block
  // grip only; a long press on the text keeps native selection.
  const touchGrip = React.useRef<{ id: string; x: number; y: number } | null>(
    null
  );
  const readOnly = useEditorReadOnly();
  const openId = usePluginOption(BlockMenuPlugin, 'openId');
  const isOpen = openId === BLOCK_CONTEXT_MENU_ID;
  const { id: pageId } = useParams<{ id: string }>();

  const handleCopyBlockLink = React.useCallback(() => {
    const nodes = editor
      .getApi(BlockSelectionPlugin)
      .blockSelection.getNodes();
    if (nodes.length === 0 || !pageId) return;
    // Use the path of the first selected block as a stable anchor reference.
    // Format: /page/:pageId#block-{path-as-hyphens}
    const [, path] = nodes[0];
    const anchor = `block-${path.join('-')}`;
    const url = `${window.location.origin}/page/${pageId}#${anchor}`;
    navigator.clipboard
      ?.writeText(url)
      .then(() => toast.success('Block link copied to clipboard'))
      .catch(() => toast.error('Failed to copy link', { duration: Infinity }));
  }, [editor, pageId]);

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
              Ask AI
            </ContextMenuItem>
            <ContextMenuItem
              onClick={() => {
                editor
                  .getTransforms(BlockSelectionPlugin)
                  .blockSelection.removeNodes();
                editor.tf.focus();
              }}
            >
              Delete
            </ContextMenuItem>
            <ContextMenuItem
              onClick={() => {
                editor
                  .getTransforms(BlockSelectionPlugin)
                  .blockSelection.duplicate();
              }}
            >
              Duplicate
              {/* <ContextMenuShortcut>⌘ + D</ContextMenuShortcut> */}
            </ContextMenuItem>
            <ContextMenuItem onClick={handleCopyBlockLink}>
              Copy link to block
            </ContextMenuItem>
            <ContextMenuSub>
              <ContextMenuSubTrigger>Turn into</ContextMenuSubTrigger>
              <ContextMenuSubContent className="w-48">
                <ContextMenuItem onClick={() => handleTurnInto(KEYS.p)}>
                  Paragraph
                </ContextMenuItem>

                <ContextMenuItem onClick={() => handleTurnInto(KEYS.h1)}>
                  Heading 1
                </ContextMenuItem>
                <ContextMenuItem onClick={() => handleTurnInto(KEYS.h2)}>
                  Heading 2
                </ContextMenuItem>
                <ContextMenuItem onClick={() => handleTurnInto(KEYS.h3)}>
                  Heading 3
                </ContextMenuItem>
                <ContextMenuItem
                  onClick={() => handleTurnInto(KEYS.blockquote)}
                >
                  Blockquote
                </ContextMenuItem>
                <ContextMenuItem
                  onClick={() => handleTurnInto(KEYS.codeDrawing)}
                >
                  Code Drawing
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
              Indent
            </ContextMenuItem>
            <ContextMenuItem
              onClick={() =>
                editor
                  .getTransforms(BlockSelectionPlugin)
                  .blockSelection.setIndent(-1)
              }
            >
              Outdent
            </ContextMenuItem>
            <ContextMenuSub>
              <ContextMenuSubTrigger>Align</ContextMenuSubTrigger>
              <ContextMenuSubContent className="w-48">
                <ContextMenuItem onClick={() => handleAlign('left')}>
                  Left
                </ContextMenuItem>
                <ContextMenuItem onClick={() => handleAlign('center')}>
                  Center
                </ContextMenuItem>
                <ContextMenuItem onClick={() => handleAlign('right')}>
                  Right
                </ContextMenuItem>
              </ContextMenuSubContent>
            </ContextMenuSub>
          </ContextMenuGroup>
        </ContextMenuContent>
      )}
    </ContextMenu>
  );
}
