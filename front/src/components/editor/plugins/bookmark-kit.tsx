'use client';

import * as React from 'react';
import { createPlatePlugin } from 'platejs/react';
import { PlateElement, type PlateElementProps, useEditorRef, useReadOnly } from 'platejs/react';
import type { TElement } from 'platejs';
import { BookmarkIcon, ExternalLink, Loader2, RefreshCw } from 'lucide-react';
import { toast } from 'sonner';
import { unfurlUrl, type UnfurlResult } from '@/lib/api';
import { apiErrorMessage } from '@/lib/errorMessages';
import { ItemMenu, ItemMenuItem } from '@/components/ui/item-menu';
import { useTranslation } from 'react-i18next';

interface TBookmarkElement extends TElement {
  type: 'bookmark';
  url?: string;
  title?: string;
  description?: string;
  image?: string;
  favicon?: string;
  siteName?: string;
  fetchedAt?: string;
  /** Present when the last unfurl attempt failed; shown in the error state. */
  errorMessage?: string;
}

/**
 * Bookmark Block — a rich preview card for an external URL.
 *
 * States:
 *  - **empty**: just inserted, no URL yet → shows a URL input
 *  - **loading**: fetch in flight → shows a spinner card
 *  - **filled**: metadata resolved → shows clickable preview card
 *  - **error**: fetch failed → shows URL + retry button
 *
 * Unfurl data is stored directly on the node so re-renders don't refetch.
 * Right-click, long press or Shift+F10 on the card opens Reload metadata,
 * Copy link and Open in new tab (local change: shared item menu).
 */
export function BookmarkElement(props: PlateElementProps<TBookmarkElement>) {
  const editor = useEditorRef();
  const readOnly = useReadOnly();
  const element = props.element;
  const hasData = !!element.url && !!element.title;
  const hasError = !!element.errorMessage;
  const hasUrl = !!element.url;

  const [loading, setLoading] = React.useState(false);
  const [inputValue, setInputValue] = React.useState('');
  const { t } = useTranslation(['editor', 'common']);

  const updateElement = React.useCallback(
    (patch: Partial<TBookmarkElement>) => {
      const path = editor.api.findPath(element);
      if (!path) return;
      editor.tf.setNodes(patch as Partial<TElement>, { at: path });
    },
    [editor, element],
  );

  const fetchMetadata = React.useCallback(
    async (url: string) => {
      setLoading(true);
      try {
        const result: UnfurlResult = await unfurlUrl(url);
        updateElement({
          url: result.url,
          title: result.title ?? result.url,
          description: result.description ?? undefined,
          image: result.image ?? undefined,
          favicon: result.favicon ?? undefined,
          siteName: result.siteName ?? undefined,
          fetchedAt: new Date().toISOString(),
          errorMessage: undefined,
        });
      } catch (e) {
        // Stored on the node: written in the language of whoever tried.
        const message = apiErrorMessage(e, 'editor') ?? t('bookmark.loadFailed');
        updateElement({
          url,
          title: undefined,
          description: undefined,
          image: undefined,
          favicon: undefined,
          siteName: undefined,
          errorMessage: message,
        });
        toast.error(t('bookmark.failedToast', { message }), { duration: Infinity });
      } finally {
        setLoading(false);
      }
    },
    [updateElement, t],
  );

  const handleSubmitUrl = React.useCallback(
    (e: React.FormEvent) => {
      e.preventDefault();
      const trimmed = inputValue.trim();
      if (!trimmed) return;
      const withScheme =
        trimmed.startsWith('http://') || trimmed.startsWith('https://')
          ? trimmed
          : `https://${trimmed}`;
      void fetchMetadata(withScheme);
    },
    [inputValue, fetchMetadata],
  );

  const handleReload = React.useCallback(() => {
    if (element.url) void fetchMetadata(element.url);
  }, [element.url, fetchMetadata]);

  const handleCopyLink = React.useCallback(() => {
    if (!element.url) return;
    navigator.clipboard
      ?.writeText(element.url)
      .then(() => toast.success(t('common:status.linkCopied')))
      .catch(() => toast.error(t('blockMenu.copyFailed'), { duration: Infinity }));
  }, [element.url, t]);

  // Empty state — show a small URL input form (nothing to a reader)
  if (!hasUrl && !loading) {
    if (readOnly) return <PlateElement {...props} />;
    return (
      <PlateElement
        {...props}
        className="my-2"
        attributes={{ ...props.attributes, contentEditable: false }}
      >
        <form
          onSubmit={handleSubmitUrl}
          className="flex items-center gap-2 rounded-md border border-dashed border-border bg-muted/30 px-3 py-2"
        >
          <BookmarkIcon size={16} className="shrink-0 text-muted-foreground" />
          <input
            type="url"
            value={inputValue}
            onChange={(ev) => setInputValue(ev.target.value)}
            placeholder={t('bookmark.urlPlaceholder')}
            autoFocus
            className="flex-1 bg-transparent text-sm outline-none placeholder:text-muted-foreground"
          />
          <button
            type="submit"
            disabled={!inputValue.trim()}
            className="rounded border border-border bg-background px-2 py-0.5 text-xs hover:bg-muted disabled:opacity-50"
          >
            {t('bookmark.submit')}
          </button>
        </form>
        {props.children}
      </PlateElement>
    );
  }

  // Loading state
  if (loading) {
    return (
      <PlateElement
        {...props}
        className="my-2"
        attributes={{ ...props.attributes, contentEditable: false }}
      >
        <div className="flex items-center gap-3 rounded-md border border-border bg-muted/20 px-4 py-3">
          <Loader2 size={16} className="shrink-0 animate-spin text-muted-foreground" />
          <span className="text-sm text-muted-foreground">{t('bookmark.loading')}</span>
        </div>
        {props.children}
      </PlateElement>
    );
  }

  // Error state — show URL with retry
  if (hasError) {
    return (
      <PlateElement
        {...props}
        className="my-2"
        attributes={{ ...props.attributes, contentEditable: false }}
      >
        <div className="group flex items-center gap-2 rounded-md border border-destructive/30 bg-destructive/5 px-3 py-2">
          <BookmarkIcon size={16} className="shrink-0 text-destructive" />
          <div className="flex min-w-0 flex-1 flex-col">
            <a
              href={element.url}
              target="_blank"
              rel="noopener noreferrer"
              className="truncate text-sm underline"
            >
              {element.url}
            </a>
            <span className="text-xs text-destructive">{element.errorMessage}</span>
          </div>
          <button
            type="button"
            onClick={handleReload}
            // Local change: Retry stays visible on touch and on keyboard focus.
            className="rounded p-1 text-muted-foreground opacity-0 transition-opacity hover:bg-muted hover:text-foreground group-hover:opacity-100 focus-visible:opacity-100 pointer-coarse:opacity-100"
            aria-label={t('common:actions.retry')}
            title={t('common:actions.retry')}
          >
            <RefreshCw size={14} />
          </button>
        </div>
        {props.children}
      </PlateElement>
    );
  }

  // Filled state — rich preview card
  if (hasData) {
    return (
      <PlateElement
        {...props}
        className="my-2"
        attributes={{ ...props.attributes, contentEditable: false }}
      >
        <ItemMenu
          render={
            <a
              href={element.url}
              target="_blank"
              rel="noopener noreferrer"
              className="group flex overflow-hidden rounded-md border border-border bg-card no-underline transition-colors hover:bg-muted/40"
            >
              <div className="flex min-w-0 flex-1 flex-col justify-between gap-1 p-3">
                <div className="flex items-start gap-2">
                  <span className="line-clamp-2 min-w-0 flex-1 text-sm font-medium text-foreground">
                    {element.title}
                  </span>
                  <ExternalLink
                    size={12}
                    className="mt-0.5 shrink-0 text-muted-foreground opacity-0 transition-opacity group-hover:opacity-100"
                  />
                </div>
                {element.description && (
                  <span className="line-clamp-2 text-xs text-muted-foreground">
                    {element.description}
                  </span>
                )}
                <div className="mt-1 flex items-center gap-1.5 text-xs text-muted-foreground">
                  {element.favicon && (
                    <img
                      src={element.favicon}
                      alt=""
                      className="h-3 w-3 shrink-0"
                      onError={(e) => {
                        (e.currentTarget as HTMLImageElement).style.display = 'none';
                      }}
                    />
                  )}
                  <span className="truncate">{element.siteName || element.url}</span>
                </div>
              </div>
              {element.image && (
                <div
                  className="hidden h-24 w-32 shrink-0 bg-muted sm:block"
                  style={{
                    backgroundImage: `url(${element.image})`,
                    backgroundSize: 'cover',
                    backgroundPosition: 'center',
                  }}
                  aria-hidden="true"
                />
              )}
            </a>
          }
        >
          <ItemMenuItem onClick={handleReload}>{t('bookmark.reload')}</ItemMenuItem>
          <ItemMenuItem onClick={handleCopyLink}>{t('bookmark.copyLink')}</ItemMenuItem>
          <ItemMenuItem
            onClick={() => window.open(element.url, '_blank', 'noopener,noreferrer')}
          >
            {t('bookmark.openInNewTab')}
          </ItemMenuItem>
        </ItemMenu>
        {props.children}
      </PlateElement>
    );
  }

  // Fallback — should not happen
  return (
    <PlateElement
      {...props}
      attributes={{ ...props.attributes, contentEditable: false }}
    >
      {props.children}
    </PlateElement>
  );
}

const bookmarkPlugin = createPlatePlugin({
  key: 'bookmark',
  node: {
    isElement: true,
    isVoid: true,
  },
}).withComponent(BookmarkElement);

export const BookmarkKit = [bookmarkPlugin];
