'use client';

import * as React from 'react';

import type { PlateEditor, PlateElementProps } from 'platejs/react';

import {
  AudioLines,
  BookmarkIcon,
  CalendarIcon,
  ChevronRightIcon,
  Code2,
  ColumnsIcon,
  Table2 as DatabaseIcon,
  FileIcon,
  FileTextIcon,
  Globe as GlobeIcon,
  Heading1Icon,
  Image as ImageIcon,
  Link2Icon,
  Heading2Icon,
  Heading3Icon,
  LightbulbIcon,
  ListIcon,
  ListOrdered,
  ListTreeIcon,
  MinusIcon,
  PilcrowIcon,
  Quote,
  RadicalIcon,
  Square,
  Table as TableIcon,
  Video,
} from 'lucide-react';
import { type TComboboxInputElement, KEYS } from 'platejs';
import { PlateElement } from 'platejs/react';

import { insertDate } from '@platejs/date';
import {
  insertAudioPlaceholder,
  insertFilePlaceholder,
  insertImagePlaceholder,
  insertVideoPlaceholder,
} from '@platejs/media';

import {
  insertBlock,
} from '@/components/editor/transforms';

import {
  InlineCombobox,
  InlineComboboxContent,
  InlineComboboxEmpty,
  InlineComboboxGroup,
  InlineComboboxGroupLabel,
  InlineComboboxInput,
  InlineComboboxItem,
} from './inline-combobox';

type Group = {
  group: string;
  items: {
    icon: React.ReactNode;
    value: string;
    onSelect: (editor: PlateEditor, value: string) => void;
    focusEditor?: boolean;
    keywords?: string[];
    label?: string;
  }[];
};

export const groups: Group[] = [
  {
    group: 'Pages',
    items: [
      {
        icon: <FileTextIcon />,
        keywords: ['page', 'subpage', 'child', 'sous-page', 'new'],
        label: 'New sub-page',
        value: 'page',
        onSelect: (editor: PlateEditor) => {
          window.dispatchEvent(new CustomEvent('devotion:create-subpage', {
            detail: { editor },
          }))
        },
      },
      {
        icon: <DatabaseIcon />,
        keywords: ['database', 'collection', 'table', 'base', 'db'],
        label: 'Database',
        value: 'database',
        onSelect: (editor: PlateEditor) => {
          window.dispatchEvent(new CustomEvent('devotion:create-database', {
            detail: { editor },
          }))
        },
      },
      {
        icon: <Link2Icon />,
        keywords: ['link', 'page', 'reference', 'lien', 'existing'],
        label: 'Link to page',
        value: 'link_to_page',
        onSelect: (editor: PlateEditor) => {
          // Delay to let the slash menu close first
          setTimeout(() => {
            const editorEl = document.querySelector('[data-slate-editor]')
            const rect = editorEl?.getBoundingClientRect()
            const sel = window.getSelection()
            const selRect = sel?.rangeCount ? sel.getRangeAt(0).getBoundingClientRect() : null
            const pos = selRect && selRect.top > 0
              ? { top: selRect.bottom + 4, left: selRect.left }
              : rect
                ? { top: rect.top + 100, left: rect.left + 64 }
                : { top: 200, left: 300 }
            window.dispatchEvent(new CustomEvent('devotion:link-to-page', {
              detail: { editor, position: pos },
            }))
          }, 50)
        },
      },
    ],
  },
  {
    group: 'Basic blocks',
    items: [
      {
        icon: <PilcrowIcon />,
        keywords: ['paragraph'],
        label: 'Text',
        value: KEYS.p,
      },
      {
        icon: <Heading1Icon />,
        keywords: ['title', 'h1'],
        label: 'Heading 1',
        value: KEYS.h1,
      },
      {
        icon: <Heading2Icon />,
        keywords: ['subtitle', 'h2'],
        label: 'Heading 2',
        value: KEYS.h2,
      },
      {
        icon: <Heading3Icon />,
        keywords: ['subtitle', 'h3'],
        label: 'Heading 3',
        value: KEYS.h3,
      },
      {
        icon: <ListIcon />,
        keywords: ['unordered', 'ul', '-'],
        label: 'Bulleted list',
        value: KEYS.ul,
      },
      {
        icon: <ListOrdered />,
        keywords: ['ordered', 'ol', '1'],
        label: 'Numbered list',
        value: KEYS.ol,
      },
      {
        icon: <Square />,
        keywords: ['checklist', 'task', 'checkbox', '[]'],
        label: 'To-do list',
        value: KEYS.listTodo,
      },
      {
        icon: <ChevronRightIcon />,
        keywords: ['collapsible', 'expandable'],
        label: 'Toggle',
        value: KEYS.toggle,
      },
      {
        icon: <Code2 />,
        keywords: ['```'],
        label: 'Code Block',
        value: KEYS.codeBlock,
      },
      {
        icon: <Quote />,
        keywords: ['citation', 'blockquote', 'quote', '>'],
        label: 'Blockquote',
        value: KEYS.blockquote,
      },
      {
        icon: <MinusIcon />,
        keywords: ['divider', 'separator', 'line', '---'],
        label: 'Divider',
        value: KEYS.hr,
      },
      {
        icon: <LightbulbIcon />,
        keywords: ['note', 'info', 'warning'],
        label: 'Callout',
        value: KEYS.callout,
      },
      {
        icon: <ListTreeIcon />,
        keywords: ['toc', 'table of contents', 'outline'],
        label: 'Table of Contents',
        value: KEYS.toc,
      },
      {
        icon: <RadicalIcon />,
        keywords: ['equation', 'math', 'formula', 'latex', 'katex'],
        label: 'Equation',
        value: KEYS.equation,
      },
      {
        icon: <CalendarIcon />,
        keywords: ['date', 'time', 'calendar'],
        label: 'Date',
        value: KEYS.date,
        onSelect: (editor: PlateEditor) => {
          // `date` is an inline void element, not a block. Use Plate's
          // dedicated insertDate helper to insert it correctly along with
          // a trailing space so the caret moves past the inline node.
          // Seed with today's date in ISO format (YYYY-MM-DD) — matches
          // the canonical storage format used in date-node.tsx.
          const today = new Date()
          const iso = `${today.getFullYear()}-${String(today.getMonth() + 1).padStart(2, '0')}-${String(today.getDate()).padStart(2, '0')}`
          insertDate(editor, { date: iso })
        },
      },
      {
        icon: <ImageIcon />,
        keywords: ['image', 'photo', 'picture'],
        label: 'Image',
        value: KEYS.img,
        onSelect: (editor: PlateEditor) => {
          insertImagePlaceholder(editor, { select: true });
        },
      },
      {
        icon: <Video />,
        keywords: ['video', 'movie', 'mp4'],
        label: 'Video',
        value: KEYS.video,
        onSelect: (editor: PlateEditor) => {
          insertVideoPlaceholder(editor, { select: true });
        },
      },
      {
        icon: <AudioLines />,
        keywords: ['audio', 'sound', 'music', 'mp3'],
        label: 'Audio',
        value: KEYS.audio,
        onSelect: (editor: PlateEditor) => {
          insertAudioPlaceholder(editor, { select: true });
        },
      },
      {
        icon: <FileIcon />,
        keywords: ['file', 'attachment', 'upload'],
        label: 'File',
        value: KEYS.file,
        onSelect: (editor: PlateEditor) => {
          insertFilePlaceholder(editor, { select: true });
        },
      },
      {
        icon: <BookmarkIcon />,
        keywords: ['bookmark', 'link', 'preview', 'url', 'card'],
        label: 'Bookmark',
        value: 'bookmark',
      },
      {
        icon: <GlobeIcon />,
        keywords: ['embed', 'iframe', 'youtube', 'vimeo', 'tweet'],
        label: 'Embed',
        value: KEYS.mediaEmbed,
      },
      {
        icon: <TableIcon />,
        keywords: ['table', 'grid', 'spreadsheet'],
        label: 'Table',
        value: KEYS.table,
      },
      {
        icon: <ColumnsIcon />,
        keywords: ['column', 'columns', 'layout', 'split'],
        label: 'Columns',
        value: KEYS.column,
      },
      // Synced Block and Template Button stubs are intentionally hidden
      // from the slash menu until their backend persistence lands. The
      // underlying Plate plugins remain registered in DevotionEditorKit
      // so content authored before their removal still renders.
    ].map((item) => ({
      ...item,
      onSelect:
        'onSelect' in item && typeof item.onSelect === 'function'
          ? (item.onSelect as (editor: PlateEditor, value: string) => void)
          : (editor: PlateEditor, value: string) => {
              insertBlock(editor, value, { upsert: true });
            },
    })),
  },
];

export function SlashInputElement(
  props: PlateElementProps<TComboboxInputElement>
) {
  const { editor, element } = props;

  return (
    <PlateElement {...props} as="span">
      <InlineCombobox element={element} trigger="/">
        <InlineComboboxInput />

        <InlineComboboxContent>
          <InlineComboboxEmpty>No results</InlineComboboxEmpty>

          {groups.map(({ group, items }) => (
            <InlineComboboxGroup key={group}>
              <InlineComboboxGroupLabel>{group}</InlineComboboxGroupLabel>

              {items.map(
                ({ focusEditor, icon, keywords, label, value, onSelect }) => (
                  <InlineComboboxItem
                    key={value}
                    value={value}
                    onClick={() => onSelect(editor, value)}
                    label={label}
                    focusEditor={focusEditor}
                    group={group}
                    keywords={keywords}
                  >
                    <div className="mr-2 text-muted-foreground">{icon}</div>
                    {label ?? value}
                  </InlineComboboxItem>
                )
              )}
            </InlineComboboxGroup>
          ))}
        </InlineComboboxContent>
      </InlineCombobox>

      {props.children}
    </PlateElement>
  );
}
