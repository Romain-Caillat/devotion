
import type { TDateElement } from 'platejs';
import type { SlateElementProps } from 'platejs/static';

import { SlateElement } from 'platejs/static';

import { i18n } from '@/i18n';
import { formatDate } from '@/lib/format';

// Static render (export, read-only copies): read the language at render
// time through the shared instance rather than a hook.
function dateLabel(date: string): string {
  const today = new Date();
  const elementDate = new Date(date);
  const isToday =
    elementDate.getDate() === today.getDate() &&
    elementDate.getMonth() === today.getMonth() &&
    elementDate.getFullYear() === today.getFullYear();

  const isYesterday =
    new Date(today.setDate(today.getDate() - 1)).toDateString() ===
    elementDate.toDateString();
  const isTomorrow =
    new Date(today.setDate(today.getDate() + 2)).toDateString() ===
    elementDate.toDateString();

  if (isToday) return i18n.t('shell:dateChip.today');
  if (isYesterday) return i18n.t('shell:dateChip.yesterday');
  if (isTomorrow) return i18n.t('shell:dateChip.tomorrow');

  return formatDate(elementDate, {
    day: 'numeric',
    month: 'long',
    year: 'numeric',
  });
}

export function DateElementStatic(props: SlateElementProps<TDateElement>) {
  const { element } = props;

  return (
    <SlateElement as="span" className="inline-block" {...props}>
      <span className="w-fit rounded-sm bg-muted px-1 text-muted-foreground">
        {element.date ? (
          dateLabel(element.date)
        ) : (
          <span>{i18n.t('shell:dateChip.empty')}</span>
        )}
      </span>
      {props.children}
    </SlateElement>
  );
}
