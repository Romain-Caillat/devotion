import type { Block } from './types'

/**
 * Module-level cache of mentionable pages, updated by App.tsx whenever the
 * page list changes. The MentionInputElement reads from this cache.
 *
 * This pattern avoids passing pages through every Plate plugin and keeps
 * the mention UI synchronized with the app's page state.
 */
let mentionablePages: Block[] = []

export function setMentionablePages(pages: Block[]): void {
  mentionablePages = pages
}

export function getMentionablePages(): Block[] {
  return mentionablePages
}
