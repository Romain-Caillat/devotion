/**
 * Navigation for code that runs outside the router's tree: a toast's
 * action (the toaster is mounted above the router), a module-level
 * helper. The app shell registers the router's `navigate`; without it
 * (tests, a screen mounted alone) the browser loads the address.
 */
type Go = (path: string) => void

let go: Go | null = null

/** Called by the app shell, inside the router. */
export function setAppNavigator(fn: Go | null): void {
  go = fn
}

/** Go to `path` (an in-app address: pathname, search, hash). */
export function goTo(path: string): void {
  if (go) go(path)
  else window.location.assign(path)
}
