"use client"

import * as React from "react"
import { Popover as PopoverPrimitive } from "@base-ui/react/popover"

import { cn } from "@/lib/utils"
import { useIsMobile } from "@/hooks/use-is-mobile"
import { composeTouch, useSwipeToClose } from "@/hooks/use-swipe-to-close"

// Context used to wire `PopoverAnchor` to `Popover` — base-ui's
// `Popover.Root` accepts an `anchor` prop, but we don't have direct
// access to that root from a nested `PopoverAnchor`. The context lets
// the anchor register its DOM element with the nearest ancestor root,
// which then forwards it to base-ui as the positioning anchor.
const PopoverAnchorContext = React.createContext<
  ((el: HTMLElement | null) => void) | null
>(null)

// `platform/adapt-mobile-layout` — lets a sheet-mode `PopoverContent`
// close its own popover when it is swiped down, without every call site
// wiring an `open` state for it.
const PopoverCloseContext = React.createContext<(() => void) | null>(null)

function Popover({ children, actionsRef, ...props }: PopoverPrimitive.Root.Props) {
  const [anchorEl, setAnchorEl] = React.useState<HTMLElement | null>(null)
  const internalActions = React.useRef<PopoverPrimitive.Root.Actions | null>(null)
  const actions = actionsRef ?? internalActions
  const close = React.useCallback(() => actions.current?.close(), [actions])
  return (
    <PopoverAnchorContext.Provider value={setAnchorEl}>
      <PopoverCloseContext.Provider value={close}>
        <PopoverPrimitive.Root
          data-slot="popover"
          {...(anchorEl ? { anchor: anchorEl } : {})}
          {...props}
          actionsRef={actions}
        >
          {children}
        </PopoverPrimitive.Root>
      </PopoverCloseContext.Provider>
    </PopoverAnchorContext.Provider>
  )
}

function PopoverTrigger({ ...props }: PopoverPrimitive.Trigger.Props) {
  return <PopoverPrimitive.Trigger data-slot="popover-trigger" {...props} />
}

// Base UI positions the popover using either the Trigger's DOM element
// (default) or an explicit `anchor` prop on `Popover.Root`. Plate
// components pass their anchor element via `PopoverAnchor`, expecting a
// Radix-style wrapper that declares the anchor. We wrap the children in
// a transparent `<span>` whose element is registered with the nearest
// Popover via context — base-ui then positions against that element
// instead of the Trigger (which the table / column floating toolbars
// don't render at all).
function PopoverAnchor({
  children,
  virtualRef,
}: {
  children?: React.ReactNode
  asChild?: boolean
  className?: string
  virtualRef?: { current: HTMLElement | null }
}) {
  const setAnchor = React.useContext(PopoverAnchorContext)
  const handleRef = React.useCallback(
    (el: HTMLElement | null) => {
      if (virtualRef) virtualRef.current = el
      setAnchor?.(el)
    },
    [setAnchor, virtualRef],
  )
  return (
    <span data-slot="popover-anchor" ref={handleRef} style={{ display: 'contents' }}>
      {children}
    </span>
  )
}

// Base UI doesn't support Radix's onOpenAutoFocus/onCloseAutoFocus/onEscapeKeyDown
// props. We accept them here as no-op passthroughs for compatibility with Plate
// components that pass them.
type IgnoredFocusProps = {
  onOpenAutoFocus?: (event: Event) => void
  onCloseAutoFocus?: (event: Event) => void
  onEscapeKeyDown?: (event: Event) => void
}

type PopoverContentProps = Omit<
  PopoverPrimitive.Popup.Props,
  keyof IgnoredFocusProps
> &
  Pick<
    PopoverPrimitive.Positioner.Props,
    "align" | "alignOffset" | "side" | "sideOffset"
  > &
  IgnoredFocusProps & {
    /** On a phone, dock the popover to the bottom of the screen as a
     *  sheet instead of floating it next to its trigger (see
     *  `[data-sheet]` in `index.css`). Opt-in: Plate's toolbars anchor
     *  popovers to editor nodes and must keep that position. */
    sheet?: boolean
  }

function PopoverContent({
  className,
  align = "center",
  alignOffset = 0,
  side = "bottom",
  sideOffset = 4,
  onOpenAutoFocus: _onOpenAutoFocus,
  onCloseAutoFocus: _onCloseAutoFocus,
  onEscapeKeyDown: _onEscapeKeyDown,
  sheet = false,
  onTouchStart,
  onTouchMove,
  onTouchEnd,
  onTouchCancel,
  ...props
}: PopoverContentProps) {
  const isMobile = useIsMobile()
  const close = React.useContext(PopoverCloseContext)
  // A sheet can be pulled down to close it (phone only: on desktop a
  // `sheet` popover is an ordinary floating popover).
  const swipe = useSwipeToClose(close, sheet && isMobile)
  return (
    <PopoverPrimitive.Portal>
      <PopoverPrimitive.Positioner
        data-sheet={sheet || undefined}
        align={align}
        alignOffset={alignOffset}
        side={side}
        sideOffset={sideOffset}
        // Keep popovers within the viewport: flip the side when out of
        // room (default), and shift along the align axis when the
        // popup would otherwise spill off the screen edge. Audit
        // 2026-04-25 HIGH-4 / HIGH-5 — without this, FilterPopover and
        // PropertyEditor controls clip past the right edge.
        collisionAvoidance={{ side: 'flip', align: 'shift' }}
        collisionPadding={8}
        className="isolate z-50"
      >
        <PopoverPrimitive.Popup
          data-slot="popover-content"
          className={cn(
            "z-50 flex w-72 origin-(--transform-origin) flex-col gap-2.5 rounded-lg bg-popover p-2.5 text-sm text-popover-foreground shadow-md ring-1 ring-foreground/10 outline-hidden duration-100 data-[side=bottom]:slide-in-from-top-2 data-[side=inline-end]:slide-in-from-left-2 data-[side=inline-start]:slide-in-from-right-2 data-[side=left]:slide-in-from-right-2 data-[side=right]:slide-in-from-left-2 data-[side=top]:slide-in-from-bottom-2 data-open:animate-in data-open:fade-in-0 data-open:zoom-in-95 data-closed:animate-out data-closed:fade-out-0 data-closed:zoom-out-95",
            className
          )}
          {...(props as PopoverPrimitive.Popup.Props)}
          onTouchStart={composeTouch(swipe.onTouchStart, onTouchStart)}
          onTouchMove={composeTouch(swipe.onTouchMove, onTouchMove)}
          onTouchEnd={composeTouch(swipe.onTouchEnd, onTouchEnd)}
          onTouchCancel={composeTouch(swipe.onTouchCancel, onTouchCancel)}
        />
      </PopoverPrimitive.Positioner>
    </PopoverPrimitive.Portal>
  )
}

function PopoverHeader({ className, ...props }: React.ComponentProps<"div">) {
  return (
    <div
      data-slot="popover-header"
      className={cn("flex flex-col gap-0.5 text-sm", className)}
      {...props}
    />
  )
}

function PopoverTitle({ className, ...props }: PopoverPrimitive.Title.Props) {
  return (
    <PopoverPrimitive.Title
      data-slot="popover-title"
      className={cn("font-heading font-medium", className)}
      {...props}
    />
  )
}

function PopoverDescription({
  className,
  ...props
}: PopoverPrimitive.Description.Props) {
  return (
    <PopoverPrimitive.Description
      data-slot="popover-description"
      className={cn("text-muted-foreground", className)}
      {...props}
    />
  )
}

export {
  Popover,
  PopoverAnchor,
  PopoverContent,
  PopoverDescription,
  PopoverHeader,
  PopoverTitle,
  PopoverTrigger,
}
