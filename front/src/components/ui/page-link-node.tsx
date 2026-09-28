'use client';

import type { PlateElementProps } from 'platejs/react';
import type { TElement } from 'platejs';

import { FileText } from 'lucide-react';
import { PlateElement } from 'platejs/react';

import { useReadableBlock } from '@/lib/readableBlocks';
import { blockTitle } from '@/lib/utils';

interface PageLinkElement extends TElement {
  type: 'page_link';
  pageId: string;
  title: string;
}

/**
 * Link to another page. The node stores the title it had when it was
 * inserted; the link renders the page's current title instead, and
 * renders nothing at all when the viewer cannot read the page
 * (access/hide-inaccessible-objects) — an unreadable page is absent,
 * never a stale title or a dead link.
 */
export function PageLinkElement(props: PlateElementProps<PageLinkElement>) {
  const { element } = props;
  const pageId = element.pageId;
  const target = useReadableBlock(pageId);

  if (!target) {
    // Resolving (undefined) or absent (null): show nothing either way,
    // so the stored title never flashes before the answer lands.
    return (
      <PlateElement {...props}>
        <span contentEditable={false} />
        {props.children}
      </PlateElement>
    );
  }

  // The live title; an untitled page reads "Untitled" in the reader's language.
  const title = blockTitle(target);

  return (
    <PlateElement {...props}>
      <a
        href={`/page/${pageId}`}
        onClick={(e) => {
          e.preventDefault();
          window.dispatchEvent(
            new CustomEvent('devotion:navigate-page', { detail: { pageId } }),
          );
        }}
        className="flex items-center gap-2 rounded-md py-1.5 text-base text-foreground transition-colors hover:bg-muted"
        contentEditable={false}
      >
        <FileText size={18} className="shrink-0 text-muted-foreground" />
        <span className="truncate">{title}</span>
      </a>
      {props.children}
    </PlateElement>
  );
}
