'use client';

import type { TDateElement } from 'platejs';
import type { PlateElementProps } from 'platejs/react';

import { PlateElement, useReadOnly } from 'platejs/react';

import { Calendar } from '@/components/ui/calendar';
import {
  Popover,
  PopoverContent,
  PopoverTrigger,
} from '@/components/ui/popover';
import { cn } from '@/lib/utils';

function formatDateLabel(rawDate: unknown): string {
  if (!rawDate) return 'Pick a date';
  const elementDate = new Date(rawDate as string);
  if (Number.isNaN(elementDate.getTime())) return 'Pick a date';

  const today = new Date();
  const isToday =
    elementDate.getDate() === today.getDate() &&
    elementDate.getMonth() === today.getMonth() &&
    elementDate.getFullYear() === today.getFullYear();

  const yesterday = new Date(today);
  yesterday.setDate(today.getDate() - 1);
  const isYesterday = yesterday.toDateString() === elementDate.toDateString();

  const tomorrow = new Date(today);
  tomorrow.setDate(today.getDate() + 1);
  const isTomorrow = tomorrow.toDateString() === elementDate.toDateString();

  if (isToday) return 'Today';
  if (isYesterday) return 'Yesterday';
  if (isTomorrow) return 'Tomorrow';

  return elementDate.toLocaleDateString(undefined, {
    day: 'numeric',
    month: 'long',
    year: 'numeric',
  });
}

export function DateElement(props: PlateElementProps<TDateElement>) {
  const { editor, element } = props;
  const readOnly = useReadOnly();
  const label = formatDateLabel(element.date);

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
        <span
          className={cn(
            'rounded-sm bg-muted px-1 text-muted-foreground'
          )}
        >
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
                'cursor-pointer rounded-sm bg-muted px-1 text-muted-foreground hover:bg-muted-foreground/15'
              )}
              aria-label="Pick a date"
            />
          }
        >
          {label}
        </PopoverTrigger>
        <PopoverContent className="w-auto p-0">
          <Calendar
            selected={element.date ? new Date(element.date as string) : undefined}
            onSelect={(date) => {
              if (!date) return;
              editor.tf.setNodes({ date: date.toDateString() }, { at: element });
            }}
            mode="single"
            initialFocus
          />
        </PopoverContent>
      </Popover>
      {props.children}
    </PlateElement>
  );
}
