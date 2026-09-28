'use client';

import type { TDateElement } from 'platejs';
import type { PlateElementProps } from 'platejs/react';

import { PlateElement, useReadOnly } from 'platejs/react';
import {
  format,
  isToday,
  isTomorrow,
  isValid,
  isYesterday,
  parseISO,
} from 'date-fns';

import { Calendar } from '@/components/ui/calendar';
import {
  Popover,
  PopoverContent,
  PopoverTrigger,
} from '@/components/ui/popover';
import { cn } from '@/lib/utils';
import { dateFnsLocale, formatDate } from '@/lib/format';
import { i18n } from '@/i18n';
import { useTranslation } from 'react-i18next';

/**
 * Parse whatever string the element happens to carry into a Date.
 *
 * We prefer ISO format (YYYY-MM-DD) going forward — it's unambiguous,
 * locale-independent, and round-trips cleanly. Older content written with
 * toDateString() (e.g. "Mon Apr 12 2026") is still accepted via the Date
 * constructor fallback so we don't break existing documents.
 */
function parseStoredDate(raw: unknown): Date | null {
  if (typeof raw !== 'string' || raw.length === 0) return null;
  const iso = parseISO(raw);
  if (isValid(iso)) return iso;
  const fallback = new Date(raw);
  return isValid(fallback) ? fallback : null;
}

/** Serialize a Date back to the canonical YYYY-MM-DD string we store. */
function serializeDate(date: Date): string {
  return format(date, 'yyyy-MM-dd');
}

/**
 * Format a stored date for display in the page.
 * In the language on screen, with friendly labels for today/yesterday/
 * tomorrow and a compact "12 avr. 2026" / "12 Apr 2026" otherwise.
 */
function formatDateLabel(raw: unknown): string {
  const date = parseStoredDate(raw);
  if (!date) return i18n.t('editor:date.pick');

  if (isToday(date)) return i18n.t('common:dates.today');
  if (isYesterday(date)) return i18n.t('common:dates.yesterday');
  if (isTomorrow(date)) return i18n.t('common:dates.tomorrow');

  return formatDate(date, { day: 'numeric', month: 'short', year: 'numeric' });
}

export function DateElement(props: PlateElementProps<TDateElement>) {
  const { editor, element } = props;
  const readOnly = useReadOnly();
  // Subscribes to language changes; the label helpers read i18n.
  const { t } = useTranslation('editor');
  const label = formatDateLabel(element.date);
  const selected = parseStoredDate(element.date) ?? undefined;

  // Read-only short-circuit: just render the span with no popover.
  if (readOnly) {
    return (
      <PlateElement
        {...props}
        className="inline-block"
        attributes={{
          ...props.attributes,
          contentEditable: false,
        }}
      >
        <span className={cn('rounded-sm bg-muted px-1 text-muted-foreground')}>
          {label}
        </span>
        {props.children}
      </PlateElement>
    );
  }

  return (
    <PlateElement
      {...props}
      className="inline-block"
      attributes={{
        ...props.attributes,
        contentEditable: false,
      }}
    >
      <Popover>
        <PopoverTrigger
          render={
            <button
              type="button"
              className={cn(
                'cursor-pointer rounded-sm bg-muted px-1 text-muted-foreground hover:bg-muted-foreground/15',
              )}
              aria-label={t('date.pick')}
            />
          }
        >
          {label}
        </PopoverTrigger>
        <PopoverContent className="w-auto p-0">
          <Calendar
            selected={selected}
            onSelect={(date) => {
              if (!date) return;
              editor.tf.setNodes(
                { date: serializeDate(date) },
                { at: element },
              );
            }}
            mode="single"
            locale={dateFnsLocale()}
            initialFocus
          />
        </PopoverContent>
      </Popover>
      {props.children}
    </PlateElement>
  );
}
