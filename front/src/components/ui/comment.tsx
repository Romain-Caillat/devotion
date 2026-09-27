'use client';

import * as React from 'react';

import type { CreatePlateEditorOptions } from 'platejs/react';

import { getCommentKey, getDraftCommentKey } from '@platejs/comment';
import { CommentPlugin, useCommentId } from '@platejs/comment/react';
import {
  differenceInDays,
  differenceInHours,
  differenceInMinutes,
} from 'date-fns';
import {
  ArrowUpIcon,
  CheckIcon,
  PencilIcon,
  TrashIcon,
  XIcon,
} from 'lucide-react';
import {
  type NodeEntry,
  type TCommentText,
  type Value,
  KEYS,
  nanoid,
  NodeApi,
} from 'platejs';
import {
  Plate,
  useEditorPlugin,
  useEditorRef,
  usePlateEditor,
  usePluginOption,
} from 'platejs/react';

import { Avatar, AvatarFallback, AvatarImage } from '@/components/ui/avatar';
import { Button } from '@/components/ui/button';
import { ItemMenu, ItemMenuItem } from '@/components/ui/item-menu';
import { cn } from '@/lib/utils';
import { BasicMarksKit } from '@/components/editor/plugins/basic-marks-kit';
import {
  type TDiscussion,
  discussionPlugin,
} from '@/components/editor/plugins/discussion-kit';

import { Editor, EditorContainer } from './editor';
import { useTranslation } from 'react-i18next';
import { formatDate } from '@/lib/format';
import { i18n } from '@/i18n';

export type TComment = {
  id: string;
  contentRich: Value;
  createdAt: Date;
  discussionId: string;
  isEdited: boolean;
  userId: string;
};

export function Comment(props: {
  comment: TComment;
  discussionLength: number;
  editingId: string | null;
  index: number;
  setEditingId: React.Dispatch<React.SetStateAction<string | null>>;
  documentContent?: string;
  showDocumentContent?: boolean;
  onEditorClick?: () => void;
}) {
  const {
    comment,
    discussionLength,
    documentContent,
    editingId,
    index,
    setEditingId,
    showDocumentContent = false,
    onEditorClick,
  } = props;
  const { t } = useTranslation('editor');

  const editor = useEditorRef();
  const userInfo = usePluginOption(discussionPlugin, 'user', comment.userId);
  const currentUserId = usePluginOption(discussionPlugin, 'currentUserId');

  const resolveDiscussion = async (id: string) => {
    const updatedDiscussions = editor
      .getOption(discussionPlugin, 'discussions')
      .map((discussion) => {
        if (discussion.id === id) {
          return { ...discussion, isResolved: true };
        }
        return discussion;
      });
    editor.setOption(discussionPlugin, 'discussions', updatedDiscussions);
  };

  const removeDiscussion = async (id: string) => {
    const updatedDiscussions = editor
      .getOption(discussionPlugin, 'discussions')
      .filter((discussion) => discussion.id !== id);
    editor.setOption(discussionPlugin, 'discussions', updatedDiscussions);
  };

  const updateComment = async (input: {
    id: string;
    contentRich: Value;
    discussionId: string;
    isEdited: boolean;
  }) => {
    const updatedDiscussions = editor
      .getOption(discussionPlugin, 'discussions')
      .map((discussion) => {
        if (discussion.id === input.discussionId) {
          const updatedComments = discussion.comments.map((comment) => {
            if (comment.id === input.id) {
              return {
                ...comment,
                contentRich: input.contentRich,
                isEdited: true,
                updatedAt: new Date(),
              };
            }
            return comment;
          });
          return { ...discussion, comments: updatedComments };
        }
        return discussion;
      });
    editor.setOption(discussionPlugin, 'discussions', updatedDiscussions);
  };

  const { tf } = useEditorPlugin(CommentPlugin);

  // Replace to your own backend or refer to potion
  const isMyComment = currentUserId === comment.userId;

  const initialValue = comment.contentRich;

  const commentEditor = useCommentEditor(
    {
      id: comment.id,
      value: initialValue,
    },
    [initialValue]
  );

  const onCancel = () => {
    setEditingId(null);
    commentEditor.tf.replaceNodes(initialValue, {
      at: [],
      children: true,
    });
  };

  const onSave = () => {
    void updateComment({
      id: comment.id,
      contentRich: commentEditor.children,
      discussionId: comment.discussionId,
      isEdited: true,
    });
    setEditingId(null);
  };

  const onResolveComment = () => {
    void resolveDiscussion(comment.discussionId);
    tf.comment.unsetMark({ id: comment.discussionId });
  };

  const isFirst = index === 0;
  const isLast = index === discussionLength - 1;
  const isEditing = editingId && editingId === comment.id;

  // Local change: the comment carries its own menu (shared item menu:
  // right-click, long press, Shift+F10) instead of a hover-only "..."
  // button. None while editing, so the inline editor keeps the native
  // menu, and none on someone else's comment.
  const editChosen = React.useRef(false);
  const menuDisabled = !isMyComment || !!isEditing;

  const onEditComment = () => {
    editChosen.current = true;
    setEditingId(comment.id);
    setTimeout(() => {
      commentEditor.tf.focus({ edge: 'endEditor' });
    }, 0);
  };

  const onDeleteComment = () => {
    const updatedDiscussions = editor
      .getOption(discussionPlugin, 'discussions')
      .map((discussion) =>
        discussion.id === comment.discussionId
          ? {
              ...discussion,
              comments: discussion.comments.filter((c) => c.id !== comment.id),
            }
          : discussion
      );
    editor.setOption(discussionPlugin, 'discussions', updatedDiscussions);

    if (discussionLength === 1) {
      tf.comment.unsetMark({ id: comment.discussionId });
      void removeDiscussion(comment.discussionId);
    }
  };

  return (
    <ItemMenu
      disabled={menuDisabled}
      finalFocus={() => {
        const back = !editChosen.current;
        editChosen.current = false;
        return back;
      }}
      contentClassName="w-48"
      render={
        <div
          tabIndex={menuDisabled ? undefined : 0}
          className="group/comment rounded-sm outline-none focus-visible:ring-2 focus-visible:ring-ring"
          // A disabled menu must not hand the event to an enclosing block menu.
          onContextMenu={(e) => {
            if (menuDisabled) e.stopPropagation();
          }}
        >
          <div className="relative flex items-center">
            <Avatar className="size-5">
              <AvatarImage alt={userInfo?.name} src={userInfo?.avatarUrl} />
              <AvatarFallback>{userInfo?.name?.[0]}</AvatarFallback>
            </Avatar>
            <h4 className="mx-2 font-semibold text-sm leading-none">
              {/* Replace to your own backend or refer to potion */}
              {userInfo?.name}
            </h4>

            <div className="text-muted-foreground/80 text-xs leading-none">
              <span className="mr-1">
                {formatCommentDate(new Date(comment.createdAt))}
              </span>
              {comment.isEdited && <span>{t('comment.edited')}</span>}
            </div>

            {isMyComment && index === 0 && !isEditing && (
              <div className="absolute top-0 right-0 flex space-x-1 opacity-0 transition-opacity group-hover/comment:opacity-100 group-focus-within/comment:opacity-100 pointer-coarse:opacity-100">
                <Button
                  variant="ghost"
                  className="h-6 p-1 text-muted-foreground"
                  onClick={onResolveComment}
                  type="button"
                  aria-label={t('comment.resolve')}
                >
                  <CheckIcon className="size-4" />
                </Button>
              </div>
            )}
          </div>

          {isFirst && showDocumentContent && (
            <div className="relative mt-1 flex pl-[32px] text-sm text-subtle-foreground">
              {discussionLength > 1 && (
                <div className="absolute top-[5px] left-3 h-full w-0.5 shrink-0 bg-muted" />
              )}
              <div className="my-px w-0.5 shrink-0 bg-highlight" />
              {documentContent && <div className="ml-2">{documentContent}</div>}
            </div>
          )}

          <div className="relative my-1 pl-[26px]">
            {!isLast && (
              <div className="absolute top-0 left-3 h-full w-0.5 shrink-0 bg-muted" />
            )}
            <Plate readOnly={!isEditing} editor={commentEditor}>
              <EditorContainer variant="comment">
                <Editor
                  variant="comment"
                  className="w-auto grow"
                  onClick={() => onEditorClick?.()}
                />

                {isEditing && (
                  <div className="ml-auto flex shrink-0 gap-1">
                    <Button
                      size="icon"
                      variant="ghost"
                      className="size-[28px]"
                      onClick={(e: React.MouseEvent<HTMLButtonElement>) => {
                        e.stopPropagation();
                        void onCancel();
                      }}
                    >
                      <div className="flex size-5 shrink-0 items-center justify-center rounded-[50%] bg-primary/40">
                        <XIcon className="size-3 stroke-[3px] text-background" />
                      </div>
                    </Button>

                    <Button
                      size="icon"
                      variant="ghost"
                      onClick={(e: React.MouseEvent<HTMLButtonElement>) => {
                        e.stopPropagation();
                        void onSave();
                      }}
                    >
                      <div className="flex size-5 shrink-0 items-center justify-center rounded-[50%] bg-brand">
                        <CheckIcon className="size-3 stroke-[3px] text-background" />
                      </div>
                    </Button>
                  </div>
                )}
              </EditorContainer>
            </Plate>
          </div>
        </div>
      }
    >
      <ItemMenuItem onClick={onEditComment}>
        <PencilIcon className="size-4" />
        {t('comment.edit')}
      </ItemMenuItem>
      <ItemMenuItem onClick={onDeleteComment}>
        <TrashIcon className="size-4" />
        {t('comment.delete')}
      </ItemMenuItem>
      {index === 0 && (
        <ItemMenuItem onClick={onResolveComment}>
          <CheckIcon className="size-4" />
          {t('comment.resolve')}
        </ItemMenuItem>
      )}
    </ItemMenu>
  );
}

const useCommentEditor = (
  options: Omit<CreatePlateEditorOptions, 'plugins'> = {},
  deps: any[] = []
) => {
  const commentEditor = usePlateEditor(
    {
      id: 'comment',
      plugins: BasicMarksKit,
      value: [],
      ...options,
    },
    deps
  );

  return commentEditor;
};

export function CommentCreateForm({
  autoFocus = false,
  className,
  discussionId: discussionIdProp,
  focusOnMount = false,
}: {
  autoFocus?: boolean;
  className?: string;
  discussionId?: string;
  focusOnMount?: boolean;
}) {
  const { t } = useTranslation('editor');
  const discussions = usePluginOption(discussionPlugin, 'discussions');

  const editor = useEditorRef();
  const commentId = useCommentId();
  const discussionId = discussionIdProp ?? commentId;

  const userInfo = usePluginOption(discussionPlugin, 'currentUser');
  const [commentValue, setCommentValue] = React.useState<Value | undefined>();
  const commentContent = React.useMemo(
    () =>
      commentValue
        ? NodeApi.string({ children: commentValue, type: KEYS.p })
        : '',
    [commentValue]
  );
  const commentEditor = useCommentEditor();

  React.useEffect(() => {
    if (commentEditor && focusOnMount) {
      commentEditor.tf.focus();
    }
  }, [commentEditor, focusOnMount]);

  const onAddComment = React.useCallback(async () => {
    if (!commentValue) return;

    commentEditor.tf.reset();

    if (discussionId) {
      // Get existing discussion
      const discussion = discussions.find((d) => d.id === discussionId);
      if (!discussion) {
        // Mock creating suggestion
        const newDiscussion: TDiscussion = {
          id: discussionId,
          comments: [
            {
              id: nanoid(),
              contentRich: commentValue,
              createdAt: new Date(),
              discussionId,
              isEdited: false,
              userId: editor.getOption(discussionPlugin, 'currentUserId'),
            },
          ],
          createdAt: new Date(),
          isResolved: false,
          userId: editor.getOption(discussionPlugin, 'currentUserId'),
        };

        editor.setOption(discussionPlugin, 'discussions', [
          ...discussions,
          newDiscussion,
        ]);
        return;
      }

      // Create reply comment
      const comment: TComment = {
        id: nanoid(),
        contentRich: commentValue,
        createdAt: new Date(),
        discussionId,
        isEdited: false,
        userId: editor.getOption(discussionPlugin, 'currentUserId'),
      };

      // Add reply to discussion comments
      const updatedDiscussion = {
        ...discussion,
        comments: [...discussion.comments, comment],
      };

      // Filter out old discussion and add updated one
      const updatedDiscussions = discussions
        .filter((d) => d.id !== discussionId)
        .concat(updatedDiscussion);

      editor.setOption(discussionPlugin, 'discussions', updatedDiscussions);

      return;
    }

    const commentsNodeEntry = editor
      .getApi(CommentPlugin)
      .comment.nodes({ at: [], isDraft: true });

    if (commentsNodeEntry.length === 0) return;

    const documentContent = commentsNodeEntry
      .map(([node, _path]: NodeEntry<TCommentText>) => node.text)
      .join('');

    const _discussionId = nanoid();
    // Mock creating new discussion
    const newDiscussion: TDiscussion = {
      id: _discussionId,
      comments: [
        {
          id: nanoid(),
          contentRich: commentValue,
          createdAt: new Date(),
          discussionId: _discussionId,
          isEdited: false,
          userId: editor.getOption(discussionPlugin, 'currentUserId'),
        },
      ],
      createdAt: new Date(),
      documentContent,
      isResolved: false,
      userId: editor.getOption(discussionPlugin, 'currentUserId'),
    };

    editor.setOption(discussionPlugin, 'discussions', [
      ...discussions,
      newDiscussion,
    ]);

    const id = newDiscussion.id;

    commentsNodeEntry.forEach(([, path]: NodeEntry<TCommentText>) => {
      editor.tf.setNodes(
        {
          [getCommentKey(id)]: true,
        },
        { at: path, split: true }
      );
      editor.tf.unsetNodes([getDraftCommentKey()], { at: path });
    });
  }, [commentValue, commentEditor.tf, discussionId, editor, discussions]);

  return (
    <div className={cn('flex w-full', className)}>
      <div className="mt-2 mr-1 shrink-0">
        {/* Replace to your own backend or refer to potion */}
        <Avatar className="size-5">
          <AvatarImage alt={userInfo?.name} src={userInfo?.avatarUrl} />
          <AvatarFallback>{userInfo?.name?.[0]}</AvatarFallback>
        </Avatar>
      </div>

      <div className="relative flex grow gap-2">
        <Plate
          onChange={({ value }) => {
            setCommentValue(value);
          }}
          editor={commentEditor}
        >
          <EditorContainer variant="comment">
            <Editor
              variant="comment"
              className="min-h-[25px] grow pt-0.5 pr-8"
              onKeyDown={(e) => {
                if (e.key === 'Enter' && !e.shiftKey) {
                  e.preventDefault();
                  onAddComment();
                }
              }}
              placeholder={t('comment.replyPlaceholder')}
              autoComplete="off"
              autoFocus={autoFocus}
            />

            <Button
              size="icon"
              variant="ghost"
              className="absolute right-0.5 bottom-0.5 ml-auto size-6 shrink-0"
              disabled={commentContent.trim().length === 0}
              onClick={(e) => {
                e.stopPropagation();
                onAddComment();
              }}
            >
              <div className="flex size-6 items-center justify-center rounded-full">
                <ArrowUpIcon />
              </div>
            </Button>
          </EditorContainer>
        </Plate>
      </div>
    </div>
  );
}

export const formatCommentDate = (date: Date) => {
  const now = new Date();
  const diffMinutes = differenceInMinutes(now, date);
  const diffHours = differenceInHours(now, date);
  const diffDays = differenceInDays(now, date);

  if (diffMinutes < 60) {
    return i18n.t('editor:comment.ageMinutes', { n: diffMinutes });
  }
  if (diffHours < 24) {
    return i18n.t('editor:comment.ageHours', { n: diffHours });
  }
  if (diffDays < 2) {
    return i18n.t('editor:comment.ageDays', { n: diffDays });
  }

  return formatDate(date, { dateStyle: 'short' });
};
