'use client';

import { Component, lazy, Suspense, type ReactNode } from 'react';
import type { PlateElementProps } from 'platejs/react';
import type { TElement } from 'platejs';

import { PlateElement } from 'platejs/react';
import { useTranslation } from 'react-i18next';

import { Skeleton } from '@/components/ui/skeleton';

// Lazy, like the nested database node: the view renderers must not
// weigh on every editor load.
const DatabaseView = lazy(() =>
  import('@/features/database').then((m) => ({ default: m.DatabaseView })),
);

export interface LinkedViewElement extends TElement {
  type: 'linked_view';
  linkedViewId: string;
}

/**
 * `databases/embed-linked-views` — the void marker of a linked view in a
 * page body. It carries ONLY `linkedViewId`, never the source's id: the
 * server holds which database it shows, and answers a reader who may
 * not read that database exactly as if the view did not exist.
 *
 * Rendered as an inline database (`DatabaseView` embedded, in linked
 * mode): the source's title as a link, one view, no tab strip. When the
 * reader may not see it (or its source is in the trash), nothing at all
 * is rendered here: no title, no count, no message. An editor of the
 * page can still remove the empty spot with the keyboard.
 */
export function LinkedViewElement(props: PlateElementProps<LinkedViewElement>) {
  const { element } = props;
  const linkedViewId = element.linkedViewId;

  return (
    <PlateElement {...props}>
      <div
        // Typing inside the embedded view's inputs must never reach the
        // editor (caret theft, shortcuts).
        onKeyDown={(e) => e.stopPropagation()}
        onKeyUp={(e) => e.stopPropagation()}
        contentEditable={false}
        className="my-2 w-full"
      >
        {linkedViewId ? (
          <Suspense fallback={<LinkedViewSkeleton />}>
            <LinkedViewErrorBoundary>
              <DatabaseView linkedViewId={linkedViewId} embedded notFoundFallback={<Absent />} />
            </LinkedViewErrorBoundary>
          </Suspense>
        ) : (
          <Absent />
        )}
      </div>
      {props.children}
    </PlateElement>
  );
}

function LinkedViewSkeleton() {
  const { t } = useTranslation('linkedViews');
  return (
    <div className="w-full" role="status" aria-label={t('view.loading')}>
      <Skeleton className="mb-3 h-5 w-1/4" />
      <Skeleton className="h-24 w-full" />
    </div>
  );
}

/** Unreadable, deleted, or source in the trash: nothing, and nothing
 *  that says so. */
function Absent() {
  return <div data-testid="absent-linked-view" aria-hidden="true" />;
}

function FailedLinkedView() {
  const { t } = useTranslation('linkedViews');
  return <p className="px-1 py-1.5 text-sm text-muted-foreground">{t('view.failed')}</p>;
}

// An unexpected render failure degrades to one quiet line, never a
// blank editor or a thrown exception.
class LinkedViewErrorBoundary extends Component<{ children: ReactNode }, { failed: boolean }> {
  state = { failed: false };

  static getDerivedStateFromError() {
    return { failed: true };
  }

  render() {
    if (this.state.failed) return <FailedLinkedView />;
    return this.props.children;
  }
}
