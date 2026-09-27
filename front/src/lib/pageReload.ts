/**
 * access/account-menu — leave the app for `path` with a full page load.
 *
 * Signing out goes through here rather than an in-app navigation: a
 * fresh page is the one reset that forgets everything the previous
 * account left in memory (the GraphQL cache, the realtime socket opened
 * with its token, module caches, screen state). Its own module so tests
 * can replace it (jsdom cannot navigate).
 */
export function reloadTo(path: string): void {
  window.location.replace(path)
}
