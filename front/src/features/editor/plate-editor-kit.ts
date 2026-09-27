import type { Value } from 'platejs';
import { TrailingBlockPlugin } from 'platejs';
import type { TPlateEditor } from 'platejs/react';
import { useEditorRef } from 'platejs/react';

import { AutoformatKit } from '@/components/editor/plugins/autoformat-kit';
import { BasicBlocksKit } from '@/components/editor/plugins/basic-blocks-kit';
import { BasicMarksKit } from '@/components/editor/plugins/basic-marks-kit';
import { BlockMenuKit } from '@/components/editor/plugins/block-menu-kit';
import { BlockPlaceholderKit } from '@/components/editor/plugins/block-placeholder-kit';
import { BlockSelectionKit } from '@/components/editor/plugins/block-selection-kit';
import { BookmarkKit } from '@/components/editor/plugins/bookmark-kit';
import { CalloutKit } from '@/components/editor/plugins/callout-kit';
import { CodeBlockKit } from '@/components/editor/plugins/code-block-kit';
import { ColumnKit } from '@/components/editor/plugins/column-kit';
import { CommentKit } from '@/components/editor/plugins/comment-kit';
import { CursorOverlayKit } from '@/components/editor/plugins/cursor-overlay-kit';
import { DiscussionKit } from '@/components/editor/plugins/discussion-kit';
import { DuplicateBlockKit } from '@/components/editor/plugins/duplicate-block-kit';
import { DateKit } from '@/components/editor/plugins/date-kit';
import { DndKit } from '@/components/editor/plugins/dnd-kit';
import { EmojiKit } from '@/components/editor/plugins/emoji-kit';
import { ExitBreakKit } from '@/components/editor/plugins/exit-break-kit';
import { FloatingToolbarKit } from '@/components/editor/plugins/floating-toolbar-kit';
import { FontKit } from '@/components/editor/plugins/font-kit';
import { IndentKit } from '@/components/editor/plugins/indent-kit';
import { LinkKit } from '@/components/editor/plugins/link-kit';
import { ListKit } from '@/components/editor/plugins/list-kit';
import { MarkdownKit } from '@/components/editor/plugins/markdown-kit';
import { MathKit } from '@/components/editor/plugins/math-kit';
import { MediaKit } from '@/components/editor/plugins/media-kit';
import { MentionKit } from '@/components/editor/plugins/mention-kit';
import { SlashKit } from '@/components/editor/plugins/slash-kit';
import { SuggestionKit } from '@/components/editor/plugins/suggestion-kit';
import { SyncedBlockKit } from '@/components/editor/plugins/synced-block-kit';
import { TableKit } from '@/components/editor/plugins/table-kit';
import { TemplateButtonKit } from '@/components/editor/plugins/template-button-kit';
import { TocKit } from '@/components/editor/plugins/toc-kit';
import { ToggleKit } from '@/components/editor/plugins/toggle-kit';
import { PageLinkKit } from '@/components/editor/plugins/page-link-kit';
import { DatabaseViewKit } from '@/components/editor/plugins/database-view-kit';
import { LinkedViewKit } from '@/components/editor/plugins/linked-view-kit';
import { CollabKit } from '@/features/editor/CollabKit';

export const DevotionEditorKit = [
  // Block menu (drag handle + context menu)
  ...BlockMenuKit,

  // Block types
  ...BasicBlocksKit,
  ...CodeBlockKit,
  ...ToggleKit,
  ...CalloutKit,
  ...TocKit,
  ...MathKit,
  ...MediaKit,
  ...TableKit,
  ...ColumnKit,
  ...SyncedBlockKit,
  ...TemplateButtonKit,
  ...BookmarkKit,
  ...PageLinkKit,
  ...DatabaseViewKit,
  ...LinkedViewKit,
  ...LinkKit,

  // Inline elements
  ...DateKit,
  ...EmojiKit,
  ...MentionKit,

  // Marks
  ...BasicMarksKit,
  ...FontKit,

  // Annotations (suggestions must come before discussion which depends on it)
  ...SuggestionKit,
  ...CommentKit,
  ...DiscussionKit,

  // Block style
  ...ListKit,
  ...IndentKit,

  // Editing features
  ...SlashKit,
  ...AutoformatKit,
  ...CursorOverlayKit,
  ...DndKit,
  ...DuplicateBlockKit,
  ...ExitBreakKit,
  TrailingBlockPlugin,

  // Parsers
  ...MarkdownKit,

  // UI
  ...BlockPlaceholderKit,
  ...BlockSelectionKit,
  ...FloatingToolbarKit,

  // Real-time collaboration (must be last — wraps editor operations)
  ...CollabKit,
];

export type DevotionEditor = TPlateEditor<Value, (typeof DevotionEditorKit)[number]>;

export const useDevotionEditor = () => useEditorRef<DevotionEditor>();
