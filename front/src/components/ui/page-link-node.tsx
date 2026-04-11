'use client';

import type { PlateElementProps } from 'platejs/react';

import { FileText } from 'lucide-react';
import { PlateElement } from 'platejs/react';

interface PageLinkElement {
  type: 'page_link';
  pageId: string;
  title: string;
  children: [{ text: '' }];
}

export function PageLinkElement(props: PlateElementProps<PageLinkElement>) {
  const { element } = props;
  const title = element.title || 'Untitled';
  const pageId = element.pageId;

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
