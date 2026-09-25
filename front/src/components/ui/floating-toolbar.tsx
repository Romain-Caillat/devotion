'use client';

import * as React from 'react';

import {
  type FloatingToolbarState,
  flip,
  offset,
  useFloatingToolbar,
  useFloatingToolbarState,
} from '@platejs/floating';
import { useComposedRef } from '@udecode/cn';
import { KEYS } from 'platejs';
import {
  useEditorId,
  useEventEditorValue,
  usePluginOption,
} from 'platejs/react';

import { useIsMobile } from '@/hooks/use-is-mobile';
import { useKeyboardInset } from '@/hooks/use-keyboard-inset';
import { cn } from '@/lib/utils';

import { Toolbar } from './toolbar';

export function FloatingToolbar({
  children,
  className,
  state,
  ...props
}: React.ComponentProps<typeof Toolbar> & {
  state?: FloatingToolbarState;
}) {
  const editorId = useEditorId();
  const focusedEditorId = useEventEditorValue('focus');
  const isFloatingLinkOpen = !!usePluginOption({ key: KEYS.link }, 'mode');
  const isAIChatOpen = usePluginOption({ key: KEYS.aiChat }, 'open');

  const floatingToolbarState = useFloatingToolbarState({
    editorId,
    focusedEditorId,
    hideToolbar: isFloatingLinkOpen || isAIChatOpen,
    ...state,
    floatingOptions: {
      middleware: [
        offset(12),
        flip({
          fallbackPlacements: [
            'top-start',
            'top-end',
            'bottom-start',
            'bottom-end',
          ],
          padding: 12,
        }),
      ],
      placement: 'top',
      ...state?.floatingOptions,
    },
  });

  const {
    clickOutsideRef,
    hidden,
    props: rootProps,
    ref: floatingRef,
  } = useFloatingToolbar(floatingToolbarState);

  const ref = useComposedRef<HTMLDivElement>(props.ref, floatingRef);

  // platform/adapt-mobile-layout — on a phone the toolbar does not float
  // over the selection (where the OS's own copy/paste bubble and the
  // finger already are): it docks full-width at the bottom of the
  // screen, above the on-screen keyboard, with finger-sized buttons.
  const isMobile = useIsMobile();
  const keyboardInset = useKeyboardInset(isMobile && !hidden);

  if (hidden) return null;

  const dockedStyle: React.CSSProperties | undefined = isMobile
    ? {
        ...rootProps.style,
        position: 'fixed',
        top: 'auto',
        left: 0,
        right: 0,
        bottom: keyboardInset,
        transform: 'none',
        maxWidth: 'none',
        paddingBottom: keyboardInset > 0 ? undefined : 'calc(0.25rem + env(safe-area-inset-bottom))',
      }
    : undefined;

  return (
    <div ref={clickOutsideRef}>
      <Toolbar
        {...props}
        {...rootProps}
        ref={ref}
        data-docked={isMobile || undefined}
        style={dockedStyle ?? rootProps.style}
        className={cn(
          'scrollbar-hide absolute z-50 overflow-x-auto whitespace-nowrap rounded-md border bg-popover p-1 opacity-100 shadow-md print:hidden',
          'max-w-[80vw]',
          isMobile &&
            'rounded-none border-x-0 border-b-0 [&_button]:min-h-11 [&_button]:min-w-11',
          className
        )}
      >
        {children}
      </Toolbar>
    </div>
  );
}
