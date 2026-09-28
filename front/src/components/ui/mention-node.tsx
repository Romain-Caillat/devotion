'use client';

import * as React from 'react';

import type { TComboboxInputElement, TMentionElement } from 'platejs';
import type { PlateElementProps } from 'platejs/react';

import { getMentionOnSelectItem } from '@platejs/mention';
import { IS_APPLE, KEYS } from 'platejs';
import {
  PlateElement,
  useFocused,
  useReadOnly,
  useSelected,
} from 'platejs/react';

import { blockTitle, cn } from '@/lib/utils';
import { useMounted } from '@/hooks/use-mounted';
import { getMentionablePages } from '@/lib/mentionablePages';
import { useReadableBlock } from '@/lib/readableBlocks';

import {
  InlineCombobox,
  InlineComboboxContent,
  InlineComboboxEmpty,
  InlineComboboxGroup,
  InlineComboboxInput,
  InlineComboboxItem,
} from './inline-combobox';
import { useTranslation } from 'react-i18next';

export function MentionElement(
  props: PlateElementProps<TMentionElement> & {
    prefix?: string;
  }
) {
  const element = props.element;

  const selected = useSelected();
  const focused = useFocused();
  const mounted = useMounted();
  const readOnly = useReadOnly();

  // The mentioned page's id: Plate stores it as `key`; older nodes
  // carried `pageId`.
  const mentioned = element as TMentionElement & { pageId?: string };
  const pageId =
    mentioned.pageId ?? (typeof mentioned.key === 'string' ? mentioned.key : undefined);
  // access/hide-inaccessible-objects — the node stores the title it had
  // when inserted. Render the page's current title, and nothing at all
  // when the viewer cannot read it (or while that is being resolved).
  const target = useReadableBlock(pageId);

  if (!target) {
    return (
      <PlateElement
        {...props}
        as="span"
        attributes={{ ...props.attributes, contentEditable: false }}
      >
        {props.children}
      </PlateElement>
    );
  }
  // The live title; an untitled page reads "Untitled" in the reader's language.
  const label = blockTitle(target);

  const handleClick = (e: React.MouseEvent) => {
    if (readOnly) {
      e.preventDefault();
      if (pageId) {
        window.dispatchEvent(
          new CustomEvent('devotion:navigate-page', { detail: { pageId } }),
        );
      }
    }
  };

  return (
    <PlateElement
      {...props}
      className={cn(
        'inline-block rounded-md bg-muted px-1.5 py-0.5 align-baseline font-medium text-sm',
        !readOnly && 'cursor-pointer',
        readOnly && 'cursor-pointer hover:bg-muted/70',
        selected && focused && 'ring-2 ring-ring',
        element.children[0][KEYS.bold] === true && 'font-bold',
        element.children[0][KEYS.italic] === true && 'italic',
        element.children[0][KEYS.underline] === true && 'underline'
      )}
      attributes={{
        ...props.attributes,
        contentEditable: false,
        'data-slate-value': label,
        draggable: true,
        onClick: handleClick,
      }}
    >
      {mounted && IS_APPLE ? (
        // Mac OS IME https://github.com/ianstormtaylor/slate/issues/3490
        <>
          {props.children}
          {props.prefix}
          {label}
        </>
      ) : (
        // Others like Android https://github.com/ianstormtaylor/slate/pull/5360
        <>
          {props.prefix}
          {label}
          {props.children}
        </>
      )}
    </PlateElement>
  );
}

const onSelectItem = getMentionOnSelectItem<{
  key: string;
  text: string;
  pageId: string;
}>({
  key: 'pageId',
});

export function MentionInputElement(
  props: PlateElementProps<TComboboxInputElement>
) {
  const { editor, element } = props;
  const [search, setSearch] = React.useState('');
  const { t } = useTranslation('editor');

  // Read from module cache updated by App.tsx
  const pages = getMentionablePages();
  const items = pages.slice(0, 100).map((p) => ({
    key: p.id,
    text: blockTitle(p),
    pageId: p.id,
    icon: (p.properties.icon as string) || null,
  }));

  const filtered = search
    ? items.filter((item) =>
        item.text.toLowerCase().includes(search.toLowerCase()),
      )
    : items;

  return (
    <PlateElement {...props} as="span">
      <InlineCombobox
        value={search}
        element={element}
        setValue={setSearch}
        showTrigger={false}
        trigger="@"
      >
        <span className="inline-block rounded-md bg-muted px-1.5 py-0.5 align-baseline text-sm ring-ring focus-within:ring-2">
          <InlineComboboxInput />
        </span>

        <InlineComboboxContent className="my-1.5">
          <InlineComboboxEmpty>{t('mention.noPages')}</InlineComboboxEmpty>

          <InlineComboboxGroup>
            {filtered.map((item) => (
              <InlineComboboxItem
                key={item.key}
                value={item.text}
                onClick={() => onSelectItem(editor, item, search)}
              >
                <span className="mr-1.5">
                  {item.icon ?? '📄'}
                </span>
                {item.text}
              </InlineComboboxItem>
            ))}
          </InlineComboboxGroup>
        </InlineComboboxContent>
      </InlineCombobox>

      {props.children}
    </PlateElement>
  );
}

