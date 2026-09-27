'use client';

import * as React from 'react';
import { createPlatePlugin } from 'platejs/react';
import { PlateElement, type PlateElementProps } from 'platejs/react';
import type { TElement } from 'platejs';
import { Link2, RefreshCw } from 'lucide-react';
import { ApiError, getPage } from '@/lib/api';
import { blockTitle } from '@/lib/utils';
import { useTranslation } from 'react-i18next';
import { apiErrorMessage } from '@/lib/errorMessages';

interface TSyncedBlockElement extends TElement {
  type: 'synced_block';
  sourcePageId: string;
}

/**
 * Synced Block — a read-only reference to another page's content.
 *
 * Simple v1: stores a sourcePageId; on render, fetches the source page
 * and displays a snippet plus a navigate link. Not bidirectionally synced
 * — intentional trade-off to avoid content duplication and conflict
 * resolution complexity.
 */
export function SyncedBlockElement(props: PlateElementProps<TSyncedBlockElement>) {
  const element = props.element;
  const [sourceTitle, setSourceTitle] = React.useState<string>('');
  const [sourceIcon, setSourceIcon] = React.useState<string | null>(null);
  const [loading, setLoading] = React.useState(true);
  const [error, setError] = React.useState<string | null>(null);
  const { t } = useTranslation('editor');
  // access/hide-inaccessible-objects — a source the viewer cannot read
  // (or a deleted one: the server answers both alike) is absent.
  const [absent, setAbsent] = React.useState(false);

  const loadSource = React.useCallback(() => {
    if (!element.sourcePageId) return;
    setLoading(true);
    setError(null);
    setAbsent(false);
    getPage(element.sourcePageId)
      .then((page) => {
        setSourceTitle(blockTitle(page));
        setSourceIcon((page.properties.icon as string) || null);
      })
      .catch((e) => {
        if (e instanceof ApiError && (e.status === 404 || e.code === 'NOT_FOUND')) {
          setAbsent(true);
        } else {
          setError(apiErrorMessage(e, 'editor') ?? t('synced.loadFailed'));
        }
      })
      .finally(() => setLoading(false));
  }, [element.sourcePageId, t]);

  React.useEffect(() => {
    loadSource();
  }, [loadSource]);

  const handleNavigate = () => {
    if (element.sourcePageId) {
      window.dispatchEvent(
        new CustomEvent('devotion:navigate-page', {
          detail: { pageId: element.sourcePageId },
        }),
      );
    }
  };

  if (absent) {
    return (
      <PlateElement
        {...props}
        attributes={{ ...props.attributes, contentEditable: false }}
      >
        {props.children}
      </PlateElement>
    );
  }

  return (
    <PlateElement
      {...props}
      className="my-2 rounded-md border-l-4 border-primary bg-primary/5 px-4 py-3"
      attributes={{
        ...props.attributes,
        contentEditable: false,
      }}
    >
      <div className="flex items-center gap-2 text-sm">
        <Link2 size={14} className="shrink-0 text-primary" />
        {loading && <span className="text-muted-foreground">{t('synced.loading')}</span>}
        {error && <span className="text-destructive">{error}</span>}
        {!loading && !error && (
          <>
            <span className="text-xs font-semibold uppercase tracking-wide text-muted-foreground">
              {t('synced.from')}
            </span>
            <button
              type="button"
              onClick={handleNavigate}
              className="flex items-center gap-1 font-medium hover:underline"
            >
              {sourceIcon && <span aria-hidden="true">{sourceIcon}</span>}
              {sourceTitle}
            </button>
            <button
              type="button"
              onClick={loadSource}
              className="ml-auto rounded p-1 text-muted-foreground hover:bg-muted"
              aria-label={t('synced.refresh')}
              title={t('synced.refresh')}
            >
              <RefreshCw size={12} />
            </button>
          </>
        )}
      </div>
      {props.children}
    </PlateElement>
  );
}

const syncedBlockPlugin = createPlatePlugin({
  key: 'synced_block',
  node: {
    isElement: true,
    isVoid: true,
  },
}).withComponent(SyncedBlockElement);

export const SyncedBlockKit = [syncedBlockPlugin];
