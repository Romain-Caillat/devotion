'use client';

import * as React from 'react';

import type { PlateEditor, PlateElementProps } from 'platejs/react';

import {
  AudioLines,
  BookmarkIcon,
  CalendarIcon,
  ChevronRightIcon,
  Code2,
  Copy as CopyIcon,
  ColumnsIcon,
  Table2 as DatabaseIcon,
  SquareArrowOutUpRight as LinkedViewIcon,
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
  RefreshCw as RefreshCwIcon,
  Square,
  Table as TableIcon,
  Video,
} from 'lucide-react';
import { type TComboboxInputElement, KEYS } from 'platejs';
import { PlateElement } from 'platejs/react';

import { i18n } from '@/i18n';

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
    /** A function when the label is translated: read at render time,
     *  so it follows the interface language. */
    label?: string | (() => string);
  }[];
};

type GroupItem = Group['items'][number];

/** Items without a custom `onSelect` insert a block of their `value` type. */
function withDefaultInsert(
  item: Omit<GroupItem, 'onSelect'> & { onSelect?: GroupItem['onSelect'] }
): GroupItem {
  return {
    ...item,
    onSelect:
      item.onSelect ??
      ((editor: PlateEditor, value: string) => {
        insertBlock(editor, value, { upsert: true });
      }),
  };
}

/**
 * The block the page picker inserts once a page is chosen: a plain link
 * (`page_link`) or a synced block mirroring the source (`synced_block`).
 */
export type PagePickerKind = 'page_link' | 'synced_block' | 'linked_view';

function openPagePicker(editor: PlateEditor, kind: PagePickerKind) {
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
      detail: { editor, position: pos, kind },
    }))
  }, 50)
}

export const groups: Group[] = [
  {
    group: 'Pages',
    items: [
      {
        icon: <FileTextIcon />,
        keywords: ['page', 'subpage', 'child', 'new', 'sous-page', 'nouvelle', 'enfant'],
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
        keywords: ['database', 'collection', 'table', 'base', 'db', 'base de données', 'données'],
        label: 'Database',
        value: 'database',
        onSelect: (editor: PlateEditor) => {
          window.dispatchEvent(new CustomEvent('devotion:create-database', {
            detail: { editor },
          }))
        },
      },
      {
        // databases/embed-linked-views — show a database living elsewhere.
        icon: <LinkedViewIcon />,
        keywords: [
          'linked view', 'linked', 'view', 'database', 'embed',
          'vue liée', 'vue', 'liée', 'base liée', 'base', 'afficher une base',
        ],
        label: () => i18n.t('linkedViews:slash.label'),
        value: 'linked_view',
        onSelect: (editor: PlateEditor) => openPagePicker(editor, 'linked_view'),
      },
      {
        icon: <Link2Icon />,
        keywords: ['link', 'page', 'reference', 'existing', 'lien', 'lien vers une page', 'référence'],
        label: 'Link to page',
        value: 'link_to_page',
        onSelect: (editor: PlateEditor) => openPagePicker(editor, 'page_link'),
      },
    ],
  },
  {
    group: 'Basic blocks',
    items: [
      {
        icon: <PilcrowIcon />,
        keywords: ['paragraph', 'texte', 'paragraphe'],
        label: 'Text',
        value: KEYS.p,
      },
      {
        icon: <Heading1Icon />,
        keywords: ['title', 'h1', 'heading', 'titre', 'titre 1'],
        label: 'Heading 1',
        value: KEYS.h1,
      },
      {
        icon: <Heading2Icon />,
        keywords: ['subtitle', 'h2', 'heading', 'titre', 'titre 2', 'sous-titre'],
        label: 'Heading 2',
        value: KEYS.h2,
      },
      {
        icon: <Heading3Icon />,
        keywords: ['subtitle', 'h3', 'heading', 'titre', 'titre 3', 'sous-titre'],
        label: 'Heading 3',
        value: KEYS.h3,
      },
      {
        icon: <ListIcon />,
        keywords: ['unordered', 'ul', 'list', 'bullet', '-', 'liste', 'liste à puces', 'puces'],
        label: 'Bulleted list',
        value: KEYS.ul,
      },
      {
        icon: <ListOrdered />,
        keywords: ['ordered', 'ol', 'list', '1', 'liste', 'liste numérotée', 'numérotée'],
        label: 'Numbered list',
        value: KEYS.ol,
      },
      {
        icon: <Square />,
        keywords: ['checklist', 'task', 'checkbox', 'todo', '[]', 'tâche', 'case à cocher', 'à faire', 'liste de tâches'],
        label: 'To-do list',
        value: KEYS.listTodo,
      },
      {
        icon: <ChevronRightIcon />,
        keywords: ['collapsible', 'expandable', 'bascule', 'dépliant', 'repliable'],
        label: 'Toggle',
        value: KEYS.toggle,
      },
      {
        icon: <Code2 />,
        keywords: ['code', 'snippet', '```', 'bloc de code'],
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
        keywords: ['divider', 'separator', 'line', '---', 'séparateur', 'ligne', 'trait'],
        label: 'Divider',
        value: KEYS.hr,
      },
      {
        icon: <LightbulbIcon />,
        keywords: ['note', 'info', 'warning', 'encadré', 'remarque', 'avertissement'],
        label: 'Callout',
        value: KEYS.callout,
      },
      {
        icon: <ListTreeIcon />,
        keywords: ['toc', 'table of contents', 'outline', 'sommaire', 'table des matières', 'plan'],
        label: 'Table of Contents',
        value: KEYS.toc,
      },
      {
        icon: <RadicalIcon />,
        keywords: ['equation', 'math', 'formula', 'latex', 'katex', 'équation', 'formule', 'maths'],
        label: 'Equation',
        value: KEYS.equation,
      },
      {
        icon: <CalendarIcon />,
        keywords: ['date', 'time', 'calendar', 'jour', 'calendrier', "aujourd'hui"],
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
        keywords: ['image', 'photo', 'picture', 'img', 'illustration'],
        label: 'Image',
        value: KEYS.img,
        onSelect: (editor: PlateEditor) => {
          insertImagePlaceholder(editor, { select: true });
        },
      },
      {
        icon: <Video />,
        keywords: ['video', 'movie', 'mp4', 'vidéo', 'film'],
        label: 'Video',
        value: KEYS.video,
        onSelect: (editor: PlateEditor) => {
          insertVideoPlaceholder(editor, { select: true });
        },
      },
      {
        icon: <AudioLines />,
        keywords: ['audio', 'sound', 'music', 'mp3', 'son', 'musique', 'enregistrement'],
        label: 'Audio',
        value: KEYS.audio,
        onSelect: (editor: PlateEditor) => {
          insertAudioPlaceholder(editor, { select: true });
        },
      },
      {
        icon: <FileIcon />,
        keywords: ['file', 'attachment', 'upload', 'fichier', 'pièce jointe', 'document'],
        label: 'File',
        value: KEYS.file,
        onSelect: (editor: PlateEditor) => {
          insertFilePlaceholder(editor, { select: true });
        },
      },
      {
        icon: <BookmarkIcon />,
        keywords: ['bookmark', 'link', 'preview', 'url', 'card', 'signet', 'marque-page', 'aperçu', 'lien'],
        label: 'Bookmark',
        value: 'bookmark',
      },
      {
        icon: <GlobeIcon />,
        keywords: ['embed', 'iframe', 'youtube', 'vimeo', 'tweet', 'intégrer', 'intégration'],
        label: 'Embed',
        value: KEYS.mediaEmbed,
      },
      {
        icon: <TableIcon />,
        keywords: ['table', 'grid', 'spreadsheet', 'tableau', 'grille'],
        label: 'Table',
        value: KEYS.table,
      },
      {
        icon: <ColumnsIcon />,
        keywords: ['column', 'columns', 'layout', 'split', 'colonne', 'colonnes', 'mise en page'],
        label: 'Columns',
        value: KEYS.column,
      },
    ].map(withDefaultInsert),
  },
  {
    group: 'Advanced blocks',
    items: [
      {
        icon: <RefreshCwIcon />,
        keywords: ['synced', 'sync', 'mirror', 'reference', 'bloc synchronisé', 'synchronisé', 'miroir'],
        label: 'Synced block',
        value: 'synced_block',
        onSelect: (editor: PlateEditor) => openPagePicker(editor, 'synced_block'),
      },
      {
        icon: <CopyIcon />,
        keywords: ['template', 'button', 'repeat', 'modèle', 'bouton', 'bouton de modèle'],
        label: 'Template button',
        value: 'template_button',
      },
    ].map(withDefaultInsert),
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

              {items.map(({ focusEditor, icon, keywords, label, value, onSelect }) => {
                const text = typeof label === 'function' ? label() : label;
                return (
                  <InlineComboboxItem
                    key={value}
                    value={value}
                    onClick={() => onSelect(editor, value)}
                    label={text}
                    focusEditor={focusEditor}
                    group={group}
                    keywords={keywords}
                  >
                    <div className="mr-2 text-muted-foreground">{icon}</div>
                    {text ?? value}
                  </InlineComboboxItem>
                );
              })}
            </InlineComboboxGroup>
          ))}
        </InlineComboboxContent>
      </InlineCombobox>

      {props.children}
    </PlateElement>
  );
}
