'use client';

import * as React from 'react';

import type { TResolvedSuggestion } from '@platejs/suggestion';

import {
  acceptSuggestion,
  getSuggestionKey,
  keyId2SuggestionId,
  rejectSuggestion,
} from '@platejs/suggestion';
import { SuggestionPlugin } from '@platejs/suggestion/react';
import { CheckIcon, XIcon } from 'lucide-react';
import {
  type NodeEntry,
  type Path,
  type TElement,
  type TSuggestionText,
  ElementApi,
  KEYS,
  PathApi,
  TextApi,
} from 'platejs';
import { useEditorPlugin, usePluginOption } from 'platejs/react';

import { Avatar, AvatarFallback, AvatarImage } from '@/components/ui/avatar';
import { Button } from '@/components/ui/button';
import {
  type TDiscussion,
  discussionPlugin,
} from '@/components/editor/plugins/discussion-kit';
import { suggestionPlugin } from '@/components/editor/plugins/suggestion-kit';

import {
  type TComment,
  Comment,
  CommentCreateForm,
  formatCommentDate,
} from './comment';
import { useTranslation } from 'react-i18next';
import { i18n } from '@/i18n';
import type { ParseKeys } from 'i18next';

export interface ResolvedSuggestion extends TResolvedSuggestion {
  comments: TComment[];
}

const BLOCK_SUGGESTION = '__block__';

const MARK_KEYS: Record<string, ParseKeys<'editor'>> = {
  bold: 'suggestion.marks.bold',
  italic: 'suggestion.marks.italic',
  underline: 'suggestion.marks.underline',
  strikethrough: 'suggestion.marks.strikethrough',
  code: 'suggestion.marks.code',
  color: 'suggestion.marks.color',
  backgroundColor: 'suggestion.marks.backgroundColor',
  kbd: 'suggestion.marks.kbd',
  superscript: 'suggestion.marks.superscript',
  subscript: 'suggestion.marks.subscript',
};

/** A formatting property ("bold") as the interface names it; unknown ones stay raw. */
function markLabel(key: string): string {
  const k = MARK_KEYS[key];
  return k ? i18n.t(k, { ns: 'editor' }) : key;
}

const TYPE_TEXT_MAP: Record<string, (node?: TElement) => string> = {
  [KEYS.audio]: () => i18n.t('editor:suggestion.blocks.audio'),
  [KEYS.blockquote]: () => i18n.t('editor:suggestion.blocks.blockquote'),
  [KEYS.callout]: () => i18n.t('editor:suggestion.blocks.callout'),
  [KEYS.codeBlock]: () => i18n.t('editor:suggestion.blocks.codeBlock'),
  [KEYS.column]: () => i18n.t('editor:suggestion.blocks.column'),
  [KEYS.equation]: () => i18n.t('editor:suggestion.blocks.equation'),
  [KEYS.file]: () => i18n.t('editor:suggestion.blocks.file'),
  [KEYS.h1]: () => i18n.t('editor:suggestion.blocks.heading1'),
  [KEYS.h2]: () => i18n.t('editor:suggestion.blocks.heading2'),
  [KEYS.h3]: () => i18n.t('editor:suggestion.blocks.heading3'),
  [KEYS.h4]: () => i18n.t('editor:suggestion.blocks.heading4'),
  [KEYS.h5]: () => i18n.t('editor:suggestion.blocks.heading5'),
  [KEYS.h6]: () => i18n.t('editor:suggestion.blocks.heading6'),
  [KEYS.hr]: () => i18n.t('editor:suggestion.blocks.divider'),
  [KEYS.img]: () => i18n.t('editor:suggestion.blocks.image'),
  [KEYS.mediaEmbed]: () => i18n.t('editor:suggestion.blocks.media'),
  [KEYS.p]: (node) => {
    if (node?.[KEYS.listType] === KEYS.listTodo) return i18n.t('editor:suggestion.blocks.todoList');
    if (node?.[KEYS.listType] === KEYS.ol) return i18n.t('editor:suggestion.blocks.orderedList');
    if (node?.[KEYS.listType] === KEYS.ul) return i18n.t('editor:suggestion.blocks.list');

    return i18n.t('editor:suggestion.blocks.paragraph');
  },
  [KEYS.table]: () => i18n.t('editor:suggestion.blocks.table'),
  [KEYS.toc]: () => i18n.t('editor:suggestion.blocks.toc'),
  [KEYS.toggle]: () => i18n.t('editor:suggestion.blocks.toggle'),
  [KEYS.video]: () => i18n.t('editor:suggestion.blocks.video'),
};

export function BlockSuggestionCard({
  idx,
  isLast,
  suggestion,
}: {
  idx: number;
  isLast: boolean;
  suggestion: ResolvedSuggestion;
}) {
  const { api, editor } = useEditorPlugin(SuggestionPlugin);
  const { t } = useTranslation('editor');

  const userInfo = usePluginOption(discussionPlugin, 'user', suggestion.userId);

  const accept = (suggestion: ResolvedSuggestion) => {
    api.suggestion.withoutSuggestions(() => {
      acceptSuggestion(editor, suggestion);
    });
  };

  const reject = (suggestion: ResolvedSuggestion) => {
    api.suggestion.withoutSuggestions(() => {
      rejectSuggestion(editor, suggestion);
    });
  };

  const suggestionText2Array = (text: string) => {
    if (text === BLOCK_SUGGESTION) return [t('suggestion.lineBreaks')];

    return text.split(BLOCK_SUGGESTION).filter(Boolean);
  };

  const [editingId, setEditingId] = React.useState<string | null>(null);

  return (
    <div
      key={`${suggestion.suggestionId}-${idx}`}
      className="group/suggestion relative"
    >
      <div className="flex flex-col p-4">
        <div className="relative flex items-center">
          {/* Replace to your own backend or refer to potion */}
          <Avatar className="size-5">
            <AvatarImage alt={userInfo?.name} src={userInfo?.avatarUrl} />
            <AvatarFallback>{userInfo?.name?.[0]}</AvatarFallback>
          </Avatar>
          <h4 className="mx-2 font-semibold text-sm leading-none">
            {userInfo?.name}
          </h4>
          <div className="text-muted-foreground/80 text-xs leading-none">
            <span className="mr-1">
              {formatCommentDate(new Date(suggestion.createdAt))}
            </span>
          </div>
        </div>

        <div className="relative mt-1 mb-4 pl-[32px]">
          <div className="flex flex-col gap-2">
            {suggestion.type === 'remove' &&
              suggestionText2Array(suggestion.text!).map((text, index) => (
                <div key={index} className="flex items-center gap-2">
                  <span className="text-muted-foreground text-sm">{t('suggestion.delete')}</span>

                  <span key={index} className="text-sm">
                    {text}
                  </span>
                </div>
              ))}

            {suggestion.type === 'insert' &&
              suggestionText2Array(suggestion.newText!).map((text, index) => (
                <div key={index} className="flex items-center gap-2">
                  <span className="text-muted-foreground text-sm">{t('suggestion.add')}</span>

                  <span key={index} className="text-sm">
                    {text || t('suggestion.lineBreaks')}
                  </span>
                </div>
              ))}

            {suggestion.type === 'replace' && (
              <div className="flex flex-col gap-2">
                {suggestionText2Array(suggestion.newText!).map(
                  (text, index) => (
                    <React.Fragment key={index}>
                      <div
                        key={index}
                        className="flex items-start gap-2 text-brand/80"
                      >
                        <span className="text-sm">{t('suggestion.with')}</span>
                        <span className="text-sm">{text || t('suggestion.lineBreaks')}</span>
                      </div>
                    </React.Fragment>
                  )
                )}

                {suggestionText2Array(suggestion.text!).map((text, index) => (
                  <React.Fragment key={index}>
                    <div key={index} className="flex items-start gap-2">
                      <span className="text-muted-foreground text-sm">
                        {index === 0 ? t('suggestion.replace') : t('suggestion.delete')}
                      </span>
                      <span className="text-sm">{text || t('suggestion.lineBreaks')}</span>
                    </div>
                  </React.Fragment>
                ))}
              </div>
            )}

            {suggestion.type === 'update' && (
              <div className="flex items-center gap-2">
                <span className="text-muted-foreground text-sm">
                  {Object.keys(suggestion.properties).map((key) => (
                    <span key={key}>{t('suggestion.markRemoved', { key, label: markLabel(key) })}</span>
                  ))}

                  {Object.keys(suggestion.newProperties).map((key) => (
                    <span key={key}>
                      {t('suggestion.markAdded', { Key: key.charAt(0).toUpperCase() + key.slice(1), label: markLabel(key) })}
                    </span>
                  ))}
                </span>
                <span className="text-sm">{suggestion.newText}</span>
              </div>
            )}
          </div>
        </div>

        {suggestion.comments.map((comment, index) => (
          <Comment
            key={comment.id ?? index}
            comment={comment}
            discussionLength={suggestion.comments.length}
            documentContent="__suggestion__"
            editingId={editingId}
            index={index}
            setEditingId={setEditingId}
          />
        ))}

        {/* Local change: always mounted, shown on hover, focus and touch. */}
        <div className="absolute top-4 right-4 flex gap-2 opacity-0 transition-opacity group-hover/suggestion:opacity-100 group-focus-within/suggestion:opacity-100 pointer-coarse:opacity-100">
          <Button
            variant="ghost"
            className="size-6 p-1 text-muted-foreground pointer-coarse:size-9"
            aria-label={t('suggestion.accept')}
            onClick={() => accept(suggestion)}
          >
            <CheckIcon className="size-4" />
          </Button>

          <Button
            variant="ghost"
            className="size-6 p-1 text-muted-foreground pointer-coarse:size-9"
            aria-label={t('suggestion.reject')}
            onClick={() => reject(suggestion)}
          >
            <XIcon className="size-4" />
          </Button>
        </div>

        <CommentCreateForm discussionId={suggestion.suggestionId} />
      </div>

      {!isLast && <div className="h-px w-full bg-muted" />}
    </div>
  );
}

export const useResolveSuggestion = (
  suggestionNodes: NodeEntry<TElement | TSuggestionText>[],
  blockPath: Path
) => {
  const discussions = usePluginOption(discussionPlugin, 'discussions');

  const { api, editor, getOption, setOption } =
    useEditorPlugin(suggestionPlugin);

  suggestionNodes.forEach(([node]) => {
    const id = api.suggestion.nodeId(node);
    const map = getOption('uniquePathMap');

    if (!id) return;

    const previousPath = map.get(id);

    // If there are no suggestion nodes in the corresponding path in the map, then update it.
    if (PathApi.isPath(previousPath)) {
      const nodes = api.suggestion.node({ id, at: previousPath, isText: true });
      const parentNode = api.node(previousPath);
      let lineBreakId: string | null = null;

      if (parentNode && ElementApi.isElement(parentNode[0])) {
        lineBreakId = api.suggestion.nodeId(parentNode[0]) ?? null;
      }

      if (!nodes && lineBreakId !== id) {
        setOption('uniquePathMap', new Map(map).set(id, blockPath));
      }
    } else {
      setOption('uniquePathMap', new Map(map).set(id, blockPath));
    }
  });

  const resolvedSuggestion: ResolvedSuggestion[] = React.useMemo(() => {
    const map = getOption('uniquePathMap');

    if (suggestionNodes.length === 0) return [];

    const suggestionIds = new Set(
      suggestionNodes
        .flatMap(([node]) => {
          if (TextApi.isText(node)) {
            const dataList = api.suggestion.dataList(node);
            const includeUpdate = dataList.some(
              (data) => data.type === 'update'
            );

            if (!includeUpdate) {
              return api.suggestion.nodeId(node) ?? [];
            }

            return dataList
              .filter((data) => data.type === 'update')
              .map((d) => d.id);
          }
          if (ElementApi.isElement(node)) {
            return api.suggestion.nodeId(node) ?? [];
          }

          return [];
        })
        .filter(Boolean)
    );

    const res: ResolvedSuggestion[] = [];

    suggestionIds.forEach((id) => {
      if (!id) return;

      const path = map.get(id);

      if (!path || !PathApi.isPath(path)) return;
      if (!PathApi.equals(path, blockPath)) return;

      const entries = [
        ...editor.api.nodes<TElement | TSuggestionText>({
          at: [],
          mode: 'all',
          match: (n) =>
            (n[KEYS.suggestion] && n[getSuggestionKey(id)]) ||
            api.suggestion.nodeId(n as TElement) === id,
        }),
      ];

      // move line break to the end
      entries.sort(([, path1], [, path2]) =>
        PathApi.isChild(path1, path2) ? -1 : 1
      );

      let newText = '';
      let text = '';
      let properties: any = {};
      let newProperties: any = {};

      // overlapping suggestion
      entries.forEach(([node]) => {
        if (TextApi.isText(node)) {
          const dataList = api.suggestion.dataList(node);

          dataList.forEach((data) => {
            if (data.id === id) {
              switch (data.type) {
                case 'insert': {
                  newText += node.text;

                  break;
                }
                case 'remove': {
                  text += node.text;

                  break;
                }
                case 'update': {
                  properties = {
                    ...properties,
                    ...data.properties,
                  };

                  newProperties = {
                    ...newProperties,
                    ...data.newProperties,
                  };

                  newText += node.text;

                  break;
                }
                // No default
              }
            }
          });
        } else {
          const lineBreakData = api.suggestion.isBlockSuggestion(node)
            ? node.suggestion
            : undefined;

          if (lineBreakData?.id === keyId2SuggestionId(id)) {
            if (lineBreakData.type === 'insert') {
              newText += lineBreakData.isLineBreak
                ? BLOCK_SUGGESTION
                : BLOCK_SUGGESTION + TYPE_TEXT_MAP[node.type](node);
            } else if (lineBreakData.type === 'remove') {
              text += lineBreakData.isLineBreak
                ? BLOCK_SUGGESTION
                : BLOCK_SUGGESTION + TYPE_TEXT_MAP[node.type](node);
            }
          }
        }
      });

      if (entries.length === 0) return;

      const nodeData = api.suggestion.suggestionData(entries[0][0]);

      if (!nodeData) return;

      // const comments = data?.discussions.find((d) => d.id === id)?.comments;
      const comments =
        discussions.find((s: TDiscussion) => s.id === id)?.comments || [];
      const createdAt = new Date(nodeData.createdAt);

      const keyId = getSuggestionKey(id);

      if (nodeData.type === 'update') {
        res.push({
          comments,
          createdAt,
          keyId,
          newProperties,
          newText,
          properties,
          suggestionId: keyId2SuggestionId(id),
          type: 'update',
          userId: nodeData.userId,
        });
      } else if (newText.length > 0 && text.length > 0) {
        res.push({
          comments,
          createdAt,
          keyId,
          newText,
          suggestionId: keyId2SuggestionId(id),
          text,
          type: 'replace',
          userId: nodeData.userId,
        });
      } else if (newText.length > 0) {
        res.push({
          comments,
          createdAt,
          keyId,
          newText,
          suggestionId: keyId2SuggestionId(id),
          type: 'insert',
          userId: nodeData.userId,
        });
      } else if (text.length > 0) {
        res.push({
          comments,
          createdAt,
          keyId,
          suggestionId: keyId2SuggestionId(id),
          text,
          type: 'remove',
          userId: nodeData.userId,
        });
      }
    });

    return res;
  }, [
    api.suggestion,
    blockPath,
    discussions,
    editor.api,
    getOption,
    suggestionNodes,
  ]);

  return resolvedSuggestion;
};

export const isResolvedSuggestion = (
  suggestion: ResolvedSuggestion | TDiscussion
): suggestion is ResolvedSuggestion => 'suggestionId' in suggestion;
