'use client';

import type { Path } from 'platejs';
import type { PlateEditor } from 'platejs/react';
import { toast } from 'sonner';

import { i18n } from '@/i18n';
import { copyLinkedView, getLinkedView } from '@/lib/api';

/**
 * `databases/embed-linked-views` — a linked view belongs to one page.
 * When its marker lands somewhere it does not belong (pasted into
 * another page, or duplicated so two markers share one view), the new
 * marker gets its own copy of the view, and changing one never changes
 * the other.
 *
 * Hooked on this editor's own insertions (paste, duplicate), never on
 * rendering: a remote peer's edit arrives as an operation, not an
 * insertion, so each copy is made once, by the person who pasted.
 */

/** Transient key naming an inserted marker until it is settled. */
export const PENDING_KEY = 'linkedViewPending';

export type PendingCopy = { nonce: string; linkedViewId: string };

type AnyNode = { type?: unknown; children?: unknown; [key: string]: unknown };

/**
 * Clone `nodes`, tagging every `linked_view` marker inside with a nonce
 * so it can be found again once inserted.
 */
export function markPendingCopies<T>(nodes: T): { nodes: T; pending: PendingCopy[] } {
  const pending: PendingCopy[] = [];
  // Most insertions hold no marker: hand them through untouched.
  const hasMarker = (value: unknown): boolean => {
    if (Array.isArray(value)) return value.some(hasMarker);
    if (!value || typeof value !== 'object') return false;
    const node = value as AnyNode;
    return node.type === 'linked_view' || (Array.isArray(node.children) && node.children.some(hasMarker));
  };
  if (!hasMarker(nodes)) return { nodes, pending };
  const visit = (value: unknown): unknown => {
    if (Array.isArray(value)) return value.map(visit);
    if (!value || typeof value !== 'object') return value;
    const node = value as AnyNode;
    const out: AnyNode = { ...node };
    if (node.type === 'linked_view' && typeof node.linkedViewId === 'string' && node.linkedViewId) {
      const nonce = Math.random().toString(36).slice(2) + Date.now().toString(36);
      out[PENDING_KEY] = nonce;
      pending.push({ nonce, linkedViewId: node.linkedViewId });
    }
    if (Array.isArray(node.children)) out.children = node.children.map(visit);
    return out;
  };
  return { nodes: visit(nodes) as T, pending };
}

function pathOf(editor: PlateEditor, nonce: string): Path | undefined {
  for (const [, path] of editor.api.nodes({
    at: [],
    match: (n) => (n as AnyNode)[PENDING_KEY] === nonce,
  })) {
    return path;
  }
  return undefined;
}

function markerCount(editor: PlateEditor, linkedViewId: string): number {
  let count = 0;
  for (const _ of editor.api.nodes({
    at: [],
    match: (n) => (n as AnyNode).type === 'linked_view' && (n as AnyNode).linkedViewId === linkedViewId,
  })) {
    count += 1;
  }
  return count;
}

/**
 * Give each freshly inserted marker the view it should show: its own
 * copy when the view lives in another page or another marker already
 * shows it, else the view as is. The tag is removed either way. A view
 * the reader cannot see is left alone (it renders nothing anyway).
 */
export async function settlePendingCopies(
  editor: PlateEditor,
  pending: PendingCopy[],
  hostPageId: string | null,
): Promise<void> {
  for (const { nonce, linkedViewId } of pending) {
    const shared = markerCount(editor, linkedViewId) > 1;
    let newId: string | null = null;
    try {
      if (hostPageId) {
        const { view } = await getLinkedView(linkedViewId).catch(() => ({ view: null }));
        if (view && (view.parentId !== hostPageId || shared)) {
          newId = (await copyLinkedView(linkedViewId, hostPageId)).id;
        }
      }
    } catch {
      toast.error(i18n.t('linkedViews:toast.copyFailed'));
    }
    const path = pathOf(editor, nonce);
    if (!path) continue;
    editor.tf.withoutNormalizing(() => {
      if (newId) editor.tf.setNodes({ linkedViewId: newId } as never, { at: path });
      editor.tf.unsetNodes(PENDING_KEY, { at: path });
    });
  }
}
