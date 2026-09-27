import * as React from "react"
import type { ContextMenu as ContextMenuPrimitive } from "@base-ui/react/context-menu"

import {
  ContextMenu,
  ContextMenuContent,
  ContextMenuItem,
  ContextMenuLabel,
  ContextMenuSeparator,
  ContextMenuTrigger,
} from "@/components/ui/context-menu"

/*
 * `platform/unify-item-menus` — the one way an item (tab, row, card,
 * event, list entry) shows its actions:
 *
 * - right-click on desktop,
 * - long press on touch (Base UI's trigger runs the timer and cancels
 *   it when the finger moves),
 * - Shift+F10 or the Menu key on the focused item (added here: Base UI
 *   only listens to the pointer). A surface that is not focusable by
 *   itself needs `tabIndex={0}` for the keyboard path.
 *
 * Never a "..." button on the item, and never a hover-only control.
 * The page header menu is the exception: the title is editable text,
 * where a custom right-click would take the native text menu away.
 *
 * A long press on a DRAG grip means "drag", not "menu": the grip stops
 * `touchstart` and `contextmenu` from reaching the trigger (see the
 * grip in features/sidebar/PageTree.tsx).
 *
 * `render` is the item itself: the trigger merges its handlers, ref and
 * classes into that element, so no wrapper node is added. The element
 * must forward its ref and spread props; a dnd-kit `setNodeRef` needs a
 * merged ref. `disabled` (edit mode, a cell being typed in) gives the
 * native browser menu back.
 */

export interface ItemMenuProps {
  /** The item element the menu belongs to. */
  render: React.ReactElement
  /** The menu items (ItemMenuItem, ItemMenuSeparator, ...). */
  children: React.ReactNode
  disabled?: boolean
  open?: boolean
  onOpenChange?: (open: boolean) => void
  contentClassName?: string
  /** Where focus goes when the menu closes (default: back to the item).
   *  Pass `false` when an action moves focus elsewhere, e.g. a rename
   *  field that commits on blur. */
  finalFocus?: ContextMenuPrimitive.Popup.Props["finalFocus"]
}

function isMenuKey(event: React.KeyboardEvent) {
  return event.key === "ContextMenu" || (event.shiftKey && event.key === "F10")
}

function ItemMenu({
  render,
  children,
  disabled = false,
  open,
  onOpenChange,
  contentClassName,
  finalFocus,
}: ItemMenuProps) {
  // Browsers do fire a `contextmenu` for the keyboard shortcut, but
  // where it points differs per browser and Safari fires none. Open the
  // menu ourselves at the item's bottom-left corner; if the native event
  // follows, the menu just reopens at the same point.
  const onKeyDown = (event: React.KeyboardEvent<HTMLElement>) => {
    if (disabled || !isMenuKey(event)) return
    event.preventDefault()
    const rect = event.currentTarget.getBoundingClientRect()
    event.currentTarget.dispatchEvent(
      new MouseEvent("contextmenu", {
        bubbles: true,
        cancelable: true,
        clientX: rect.left,
        clientY: rect.bottom,
      })
    )
  }

  return (
    <ContextMenu
      disabled={disabled}
      open={open}
      onOpenChange={onOpenChange ? (next) => onOpenChange(next) : undefined}
    >
      <ContextMenuTrigger
        render={render}
        onKeyDown={onKeyDown}
        // The wrapper forces select-none; items keep desktop text
        // selection and only lose it on touch, where it fights the hold.
        className="select-auto [-webkit-touch-callout:none] pointer-coarse:select-none"
      />
      <ContextMenuContent className={contentClassName ?? "min-w-[160px]"} finalFocus={finalFocus}>
        {children}
      </ContextMenuContent>
    </ContextMenu>
  )
}

export {
  ItemMenu,
  ContextMenuItem as ItemMenuItem,
  ContextMenuSeparator as ItemMenuSeparator,
  ContextMenuLabel as ItemMenuLabel,
}
