import type { Block } from '@/lib/types'
import { blockTitle } from '@/lib/utils'

/** Lower case, accents off: "Réunion" is found by "reunion". */
export function plain(text: string): string {
  return text.normalize('NFD').replace(/\p{M}/gu, '').toLowerCase()
}

/** Every word typed starts a word of the command's label or keywords. */
export function matchesCommand(query: string, label: string, keywords = ''): boolean {
  const words = plain(`${label} ${keywords}`).split(/[^\p{L}\p{N}]+/u)
  const typed = plain(query).split(/[^\p{L}\p{N}]+/u).filter(Boolean)
  // "?" holds no word: it finds nothing, not everything.
  return typed.length > 0 && typed.every((t) => words.some((w) => w.startsWith(t)))
}

const MAX_RESULTS = 50

/**
 * What the query finds: the blocks already loaded, then what the server
 * adds. The closest titles first, in the order given among equals.
 */
export function findBlocks(query: string, loaded: Block[], fromServer: Block[]): Block[] {
  const needle = plain(query.trim())
  if (!needle) return []
  const seen = new Set<string>()
  const rank = (title: string) =>
    title === needle ? 0 : title.startsWith(needle) ? 1 : title.includes(` ${needle}`) ? 2 : 3
  return [...loaded.filter((b) => plain(blockTitle(b)).includes(needle)), ...fromServer]
    .filter((b) => !seen.has(b.id) && seen.add(b.id))
    .map((block) => ({ block, rank: rank(plain(blockTitle(block))) }))
    .sort((a, b) => a.rank - b.rank)
    .slice(0, MAX_RESULTS)
    .map((r) => r.block)
}
