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
 * A navigable block's kind as the interface names it, so copy can say
 * "Database moved to trash" instead of calling everything a page. It
 * picks a whole translated sentence (`shell:delete.done.database`),
 * never a noun glued into one: French agrees the words around the noun
 * with its gender. Shared by the sidebar toasts and the trash, which
 * since `databases/nest-in-pages` lists databases too.
 */
export type NavigableKind = "page" | "database" | "dashboard" | "view"

export function blockKind(block: Pick<Block, "type"> | undefined | null): NavigableKind {
  if (block?.type === "collection") return "database"
  if (block?.type === "dashboard") return "dashboard"
  if (block?.type === "global-view") return "view"
  return "page"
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
