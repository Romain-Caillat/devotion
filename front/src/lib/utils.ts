import { clsx, type ClassValue } from "clsx"
import { twMerge } from "tailwind-merge"
import { toast } from "sonner"
import type { Block } from "./types"

export function cn(...inputs: ClassValue[]) {
  return twMerge(clsx(inputs))
}

/**
 * Read a block's `properties.title` as a string, falling back to the
 * provided default if missing or not a string. Centralizes the cast that
 * was previously inlined ~11 times across the frontend and guards
 * against a malformed JSONB payload silently rendering `undefined`.
 */
export function blockTitle(block: Block, fallback = "Untitled"): string {
  const raw = block.properties.title
  return typeof raw === "string" && raw.length > 0 ? raw : fallback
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
