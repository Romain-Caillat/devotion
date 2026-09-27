import { clsx, type ClassValue } from "clsx"
import { twMerge } from "tailwind-merge"
import { toast } from "sonner"
import type { Block } from "./types"
import { i18n } from "@/i18n"

export function cn(...inputs: ClassValue[]) {
  return twMerge(clsx(inputs))
}

/**
 * Read a block's `properties.title` as a string, falling back to the
 * provided default if missing or not a string. Centralizes the cast that
 * was previously inlined ~11 times across the frontend and guards
 * against a malformed JSONB payload silently rendering `undefined`.
 */
export function blockTitle(block: Block, fallback = i18n.t("common:untitled")): string {
  const raw = block.properties.title
  return typeof raw === "string" && raw.length > 0 ? raw : fallback
}

/**
 * The user-facing noun for a navigable block kind, so copy can say
 * "Database moved to trash" instead of calling everything a page. Shared
 * between the sidebar delete toast and the trash surface, which since
 * `databases/nest-in-pages` lists databases too (a nested database
 * follows its page to the trash, and can also be trashed on its own).
 */
/** A block's kind as the interface names it; picks whole translated
 *  sentences (`shell:delete.done.database`), since French agrees the
 *  words around the noun with its gender. */
export type BlockKind = "page" | "database" | "dashboard" | "view"

export function blockKind(block: Pick<Block, "type"> | undefined | null): BlockKind {
  if (block?.type === "collection") return "database"
  if (block?.type === "dashboard") return "dashboard"
  if (block?.type === "global-view") return "view"
  return "page"
}

export function blockNoun(block: Pick<Block, "type"> | undefined | null): string {
  if (block?.type === "collection") return "Database"
  if (block?.type === "dashboard") return "Dashboard"
  if (block?.type === "global-view") return "View"
  return "Page"
}

/**
 * Extract a human-readable message from an unknown thrown value. Used in
 * try/catch blocks that surface failures via toast / inline error UI —
 * the fallback is shown when the thrown value is not an `Error` (e.g.
 * a string, a plain object, or `null`).
 */
export function errorMessage(e: unknown, fallback: string): string {
  return e instanceof Error ? e.message : fallback
}

/**
 * Surface a sticky error toast. `duration: Infinity` is the house
 * standard for any failed mutation that dropped user intent (autosave,
 * move, delete) — these must not disappear before the user sees them.
 */
export function toastError(message: string): void {
  toast.error(message, { duration: Infinity })
}
