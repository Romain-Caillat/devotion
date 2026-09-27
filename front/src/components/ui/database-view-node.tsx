'use client';

import { Component, lazy, Suspense, type ReactNode } from 'react';
import type { PlateElementProps } from 'platejs/react';
import type { TElement } from 'platejs';

import { Database, ExternalLink } from 'lucide-react';
import { PlateElement } from 'platejs/react';

import { Skeleton } from '@/components/ui/skeleton';
import { useTranslation } from 'react-i18next';

// Lazy — mirrors the route-level split in App.tsx (DatabaseView pulls in
// @tanstack/react-virtual + 5 view renderers). Nesting a database inside
// a page must not add that weight to every editor load.
const DatabaseView = lazy(() =>
  import('@/features/database').then((m) => ({ default: m.DatabaseView })),
);

export interface DatabaseViewElement extends TElement {
  type: 'database_view';
  collectionId: string;
}

/**
 * `nest-in-pages` — the void placeholder inserted into a page's body.
 * Per the arbiter contract it carries ONLY `collectionId`: no title, no
 * schema, no duplicated data. `parent_id` on the collection block is the
 * sole source of truth for ownership (sidebar + trash read it); this node
 * is purely a rendering anchor.
 *
 * Rendering model is Notion's *inline* database, not an embed: no frame,
 * no bounded height, no internal vertical scroll — `DatabaseView` is
 * asked to render `embedded`, which strips its own chrome (border, big
 * title, Share trigger) down to a discreet title line + a toolbar that
 * only shows on hover/focus, exactly like the rest of the editor treats
 * block handles. The page itself grows and scrolls; only a wide table
 * scrolls horizontally.
 *
 * A marker whose collection the viewer cannot load must never throw and
 * never offer "Back to home" (which would yank the user out of the page
 * they are editing). `DatabaseView` accepts a `notFoundFallback` for
 * exactly that. On NOT_FOUND the marker renders nothing at all
 * (access/hide-inaccessible-objects): the server answers a database the
 * viewer may not read exactly like a deleted one, so any placeholder
 * would tell them something is there. Transient failures keep
 * `DatabaseView`'s own Retry panel. The error boundary below catches
 * anything that slips past that path.
 */
export function DatabaseViewElement(props: PlateElementProps<DatabaseViewElement>) {
  const { element } = props;
  const collectionId = element.collectionId;

  return (
    <PlateElement {...props}>
      <div
        // Swallow keydown/keyup so typing inside the embedded database's
        // inputs (cell editors, "new entry" fields) never bubbles up into
        // the Plate editor and steals the caret or triggers shortcuts.
        onKeyDown={(e) => e.stopPropagation()}
        onKeyUp={(e) => e.stopPropagation()}
        contentEditable={false}
        className="my-2 w-full"
      >
        {collectionId ? (
          <Suspense fallback={<InlineDatabaseSkeleton />}>
            <DatabaseErrorBoundary>
              <DatabaseView
                blockId={collectionId}
                embedded
                notFoundFallback={<AbsentDatabase />}
                titleAction={<OpenFullPageLink collectionId={collectionId} />}
              />
            </DatabaseErrorBoundary>
          </Suspense>
        ) : (
          <MissingDatabasePlaceholder />
        )}
      </div>
      {props.children}
    </PlateElement>
  );
}

/**
 * "Open as full page". Handed to `DatabaseView` as `titleAction` so it
 * lands *inside* the view's title row, sharing the hover-revealed cluster
 * with the filter/sort/view controls. It used to be absolutely positioned
 * at the node's top-right corner — the exact spot the toolbar occupies —
 * so it was drawn on top of those buttons and swallowed their clicks.
 */
function OpenFullPageLink({ collectionId }: { collectionId: string }) {
  const { t } = useTranslation(['editor', 'common']);
  return (
    <a
      href={`/database/${collectionId}`}
      onClick={(e) => {
        e.preventDefault();
        window.dispatchEvent(
          new CustomEvent('devotion:navigate-page', {
            detail: { pageId: collectionId, kind: 'database' },
          }),
        );
      }}
      className="flex shrink-0 items-center gap-1 rounded px-1.5 py-1 text-xs text-muted-foreground hover:bg-muted hover:text-foreground"
      title={t('databaseView.openFullPage')}
    >
      <ExternalLink size={12} />
      {t('common:actions.open')}
    </a>
  );
}

// Fixed height (not a `Skeleton` block that could jump once the real
// content mounts) — keeps the surrounding paragraphs from reflowing
// twice while the lazy chunk + first fetch resolve.
function InlineDatabaseSkeleton() {
  return (
    <div className="w-full">
      <Skeleton className="mb-3 h-5 w-1/4" />
      <Skeleton className="h-24 w-full" />
    </div>
  );
}

/** Unreadable or deleted: nothing to show, and nothing that says so. */
function AbsentDatabase() {
  return <div data-testid="absent-database" aria-hidden="true" />;
}

function MissingDatabasePlaceholder() {
  const { t } = useTranslation('editor');
  return (
    <div className="flex items-center gap-2 rounded-md px-1 py-1.5 text-sm text-muted-foreground">
      <Database size={16} className="text-muted-foreground/60" />
      {t('databaseView.deleted')}
    </div>
  );
}

// Any unexpected render failure inside the embedded view must degrade to
// the placeholder — never a blank editor or a thrown exception. The
// NOT_FOUND case is already handled by the `notFoundFallback` prop
// above; this boundary is the last line of defense for everything else.
class DatabaseErrorBoundary extends Component<
  { children: ReactNode },
  { failed: boolean }
> {
  state = { failed: false };

  static getDerivedStateFromError() {
    return { failed: true };
  }

  render() {
    if (this.state.failed) return <MissingDatabasePlaceholder />;
    return this.props.children;
  }
}
