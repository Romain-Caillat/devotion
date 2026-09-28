'use client';

import * as React from 'react';

import type { PlateEditor, PlateElementProps } from 'platejs/react';

import {
  AudioLines,
  BookmarkIcon,
  CalendarIcon,
  ChevronRightIcon,
  Code2,
  Zap as ZapIcon,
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
import type { ParseKeys, TFunction } from 'i18next';
import { useTranslation } from 'react-i18next';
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

type EditorKey = ParseKeys<'editor'>;

/**
 * A slash menu group. Labels are stored as translation keys and
 * resolved at render time (`localizeSlashGroups`), so switching the
 * language relabels the menu. `keywords` are search data, not display
 * text: they hold English and French words on purpose, so either
 * language finds a block whatever the interface language.
 */
type Group = {
  id: 'pages' | 'basic' | 'advanced';
  groupKey: EditorKey;
  items: {
    icon: React.ReactNode;
    value: string;
    onSelect: (editor: PlateEditor, value: string) => void;
    focusEditor?: boolean;
    keywords?: string[];
    labelKey: EditorKey;
  }[];
};

type GroupItem = Group['items'][number];

/** Items without a custom `onSelect` insert a block of their `value` type. */
type GroupItemInput = Omit<GroupItem, 'onSelect'> & { onSelect?: GroupItem['onSelect'] };

function withDefaultInserts(items: GroupItemInput[]): GroupItem[] {
  return items.map(withDefaultInsert);
}

function withDefaultInsert(item: GroupItemInput): GroupItem {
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
 * (`page_link`), the page itself shown and edited in place
 * (`embedded_page`), or a database view (`linked_view`).
 */
export type PagePickerKind = 'page_link' | 'embedded_page' | 'linked_view';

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

const groups: Group[] = [
  {
    id: 'pages',
    groupKey: 'slash.groups.pages',
    items: [
      {
        icon: <FileTextIcon />,
        keywords: ['page', 'subpage', 'child', 'new', 'sous-page', 'nouvelle', 'enfant'],
        labelKey: 'slash.items.newSubpage',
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
        labelKey: 'slash.items.database',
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
        labelKey: 'slash.items.linkedView',
        value: 'linked_view',
        onSelect: (editor: PlateEditor) => openPagePicker(editor, 'linked_view'),
      },
      {
        icon: <Link2Icon />,
        keywords: ['link', 'page', 'reference', 'existing', 'lien', 'lien vers une page', 'référence'],
        labelKey: 'slash.items.linkToPage',
        value: 'link_to_page',
        onSelect: (editor: PlateEditor) => openPagePicker(editor, 'page_link'),
      },
    ],
  },
  {
    id: 'basic',
    groupKey: 'slash.groups.basic',
    items: withDefaultInserts([
      {
        icon: <PilcrowIcon />,
        keywords: ['paragraph', 'texte', 'paragraphe'],
        labelKey: 'slash.items.text',
        value: KEYS.p,
      },
      {
        icon: <Heading1Icon />,
        keywords: ['title', 'h1', 'heading', 'titre', 'titre 1'],
        labelKey: 'slash.items.heading1',
        value: KEYS.h1,
      },
      {
        icon: <Heading2Icon />,
        keywords: ['subtitle', 'h2', 'heading', 'titre', 'titre 2', 'sous-titre'],
        labelKey: 'slash.items.heading2',
        value: KEYS.h2,
      },
      {
        icon: <Heading3Icon />,
        keywords: ['subtitle', 'h3', 'heading', 'titre', 'titre 3', 'sous-titre'],
        labelKey: 'slash.items.heading3',
        value: KEYS.h3,
      },
      {
        icon: <ListIcon />,
        keywords: ['unordered', 'ul', 'list', 'bullet', '-', 'liste', 'liste à puces', 'puces'],
        labelKey: 'slash.items.bulletedList',
        value: KEYS.ul,
      },
      {
        icon: <ListOrdered />,
        keywords: ['ordered', 'ol', 'list', '1', 'liste', 'liste numérotée', 'numérotée'],
        labelKey: 'slash.items.numberedList',
        value: KEYS.ol,
      },
      {
        icon: <Square />,
        keywords: ['checklist', 'task', 'checkbox', 'todo', '[]', 'tâche', 'case à cocher', 'à faire', 'liste de tâches'],
        labelKey: 'slash.items.todoList',
        value: KEYS.listTodo,
      },
      {
        icon: <ChevronRightIcon />,
        keywords: ['collapsible', 'expandable', 'bascule', 'dépliant', 'repliable'],
        labelKey: 'slash.items.toggle',
        value: KEYS.toggle,
      },
      {
        icon: <Code2 />,
        keywords: ['code', 'snippet', '```', 'bloc de code'],
        labelKey: 'slash.items.codeBlock',
        value: KEYS.codeBlock,
      },
      {
        icon: <Quote />,
        keywords: ['citation', 'blockquote', 'quote', '>'],
        labelKey: 'slash.items.blockquote',
        value: KEYS.blockquote,
      },
      {
        icon: <MinusIcon />,
        keywords: ['divider', 'separator', 'line', '---', 'séparateur', 'ligne', 'trait'],
        labelKey: 'slash.items.divider',
        value: KEYS.hr,
      },
      {
        icon: <LightbulbIcon />,
        keywords: ['note', 'info', 'warning', 'encadré', 'remarque', 'avertissement'],
        labelKey: 'slash.items.callout',
        value: KEYS.callout,
      },
      {
        icon: <ListTreeIcon />,
        keywords: ['toc', 'table of contents', 'outline', 'sommaire', 'table des matières', 'plan'],
        labelKey: 'slash.items.toc',
        value: KEYS.toc,
      },
      {
        icon: <RadicalIcon />,
        keywords: ['equation', 'math', 'formula', 'latex', 'katex', 'équation', 'formule', 'maths'],
        labelKey: 'slash.items.equation',
        value: KEYS.equation,
      },
      {
        icon: <CalendarIcon />,
        keywords: ['date', 'time', 'calendar', 'jour', 'calendrier', "aujourd'hui"],
        labelKey: 'slash.items.date',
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
        labelKey: 'slash.items.image',
        value: KEYS.img,
        onSelect: (editor: PlateEditor) => {
          insertImagePlaceholder(editor, { select: true });
        },
      },
      {
        icon: <Video />,
        keywords: ['video', 'movie', 'mp4', 'vidéo', 'film'],
        labelKey: 'slash.items.video',
        value: KEYS.video,
        onSelect: (editor: PlateEditor) => {
          insertVideoPlaceholder(editor, { select: true });
        },
      },
      {
        icon: <AudioLines />,
        keywords: ['audio', 'sound', 'music', 'mp3', 'son', 'musique', 'enregistrement'],
        labelKey: 'slash.items.audio',
        value: KEYS.audio,
        onSelect: (editor: PlateEditor) => {
          insertAudioPlaceholder(editor, { select: true });
        },
      },
      {
        icon: <FileIcon />,
        keywords: ['file', 'attachment', 'upload', 'fichier', 'pièce jointe', 'document'],
        labelKey: 'slash.items.file',
        value: KEYS.file,
        onSelect: (editor: PlateEditor) => {
          insertFilePlaceholder(editor, { select: true });
        },
      },
      {
        icon: <BookmarkIcon />,
        keywords: ['bookmark', 'link', 'preview', 'url', 'card', 'signet', 'marque-page', 'aperçu', 'lien'],
        labelKey: 'slash.items.bookmark',
        value: 'bookmark',
      },
      {
        icon: <GlobeIcon />,
        keywords: ['embed', 'iframe', 'youtube', 'vimeo', 'tweet', 'intégrer', 'intégration'],
        labelKey: 'slash.items.embed',
        value: KEYS.mediaEmbed,
      },
      {
        icon: <TableIcon />,
        keywords: ['table', 'grid', 'spreadsheet', 'tableau', 'grille'],
        labelKey: 'slash.items.table',
        value: KEYS.table,
      },
      {
        icon: <ColumnsIcon />,
        keywords: ['column', 'columns', 'layout', 'split', 'colonne', 'colonnes', 'mise en page'],
        labelKey: 'slash.items.columns',
        value: KEYS.column,
      },
    ]),
  },
  {
    id: 'advanced',
    groupKey: 'slash.groups.advanced',
    items: withDefaultInserts([
      {
        icon: <RefreshCwIcon />,
        keywords: ['embed', 'embedded page', 'synced', 'sync', 'mirror', 'page intégrée', 'intégrer', 'synchronisé', 'miroir'],
        labelKey: 'slash.items.embeddedPage',
        value: 'embedded_page',
        onSelect: (editor: PlateEditor) => openPagePicker(editor, 'embedded_page'),
      },
      {
        icon: <ZapIcon />,
        keywords: ['action', 'button', 'template', 'shortcut', 'bouton', "bouton d'action", 'modèle', 'raccourci'],
        labelKey: 'slash.items.actionButton',
        value: 'template_button',
      },
    ]),
  },
];

/**
 * The slash menu in the language on screen: `group` and `label` are
 * the displayed (and searched) texts.
 */
export function localizeSlashGroups(t: TFunction<'editor'>) {
  return groups.map(({ groupKey, items, ...rest }) => ({
    ...rest,
    group: t(groupKey),
    items: items.map(({ labelKey, ...item }) => ({ ...item, label: t(labelKey) })),
  }));
}

export function SlashInputElement(
  props: PlateElementProps<TComboboxInputElement>
) {
  const { editor, element } = props;
  const { t } = useTranslation(['editor', 'common']);

  return (
    <PlateElement {...props} as="span">
      <InlineCombobox element={element} trigger="/">
        <InlineComboboxInput />

        <InlineComboboxContent>
          <InlineComboboxEmpty>{t('common:search.noResults')}</InlineComboboxEmpty>

          {localizeSlashGroups(t).map(({ group, items }) => (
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
