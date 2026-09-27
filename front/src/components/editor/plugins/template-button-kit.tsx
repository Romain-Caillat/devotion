'use client';

import { createPlatePlugin } from 'platejs/react';
import {
  PlateElement,
  type PlateElementProps,
  useEditorRef,
  useReadOnly,
} from 'platejs/react';
import type { TElement } from 'platejs';
import { Copy, Edit2 } from 'lucide-react';
import { useTranslation } from 'react-i18next';

interface TTemplateButtonElement extends TElement {
  type: 'template_button';
  label: string;
  template: TElement[];
}

/**
 * Template Button — a click-to-insert template block.
 *
 * Stores a label and a serialized list of Slate nodes as the template.
 * Clicking the button inserts the template below the button itself.
 * Right-click or edit icon opens a simple prompt to change the label.
 */
export function TemplateButtonElement(
  props: PlateElementProps<TTemplateButtonElement>,
) {
  const editor = useEditorRef();
  const { t } = useTranslation('editor');
  // A read-only page (e.g. opened through a share link) never saves, so
  // inserting or editing there would only fake a change.
  const readOnly = useReadOnly();
  const element = props.element;
  const label = element.label || t('templateButton.defaultLabel');
  const template = element.template || [];

  const handleInsert = () => {
    // Find our own path and insert template nodes after us
    const path = editor.api.findPath(element);
    if (!path) return;
    const afterPath = [...path];
    afterPath[afterPath.length - 1] = (afterPath[afterPath.length - 1] as number) + 1;
    const clones = template.map((n) => JSON.parse(JSON.stringify(n))) as TElement[];
    if (clones.length === 0) {
      // Default template: a single paragraph
      clones.push({ type: 'p', children: [{ text: '' }] } as TElement);
    }
    editor.tf.insertNodes(clones, { at: afterPath, select: true });
  };

  const handleEditLabel = () => {
    const newLabel = window.prompt(t('templateButton.labelPrompt'), label);
    if (newLabel && newLabel !== label) {
      const path = editor.api.findPath(element);
      if (path) {
        editor.tf.setNodes({ label: newLabel } as Partial<TTemplateButtonElement>, {
          at: path,
        });
      }
    }
  };

  const handleCaptureTemplate = () => {
    // Capture the block immediately following this button as the new template
    const path = editor.api.findPath(element);
    if (!path) return;
    const nextPath = [...path];
    nextPath[nextPath.length - 1] = (nextPath[nextPath.length - 1] as number) + 1;
    const nextNode = editor.api.node(nextPath);
    if (!nextNode) {
      window.alert(t('templateButton.nothingBelow'));
      return;
    }
    const captured = [JSON.parse(JSON.stringify(nextNode[0]))] as TElement[];
    editor.tf.setNodes(
      { template: captured } as Partial<TTemplateButtonElement>,
      { at: path },
    );
    window.alert(t('templateButton.captured'));
  };

  return (
    <PlateElement
      {...props}
      className="my-2 flex items-center gap-2"
      attributes={{
        ...props.attributes,
        contentEditable: false,
      }}
    >
      <button
        type="button"
        onClick={handleInsert}
        disabled={readOnly}
        className="inline-flex items-center gap-2 rounded-md border border-primary/30 bg-primary/5 px-3 py-1.5 text-sm font-medium text-primary hover:bg-primary/10 disabled:pointer-events-none disabled:opacity-60"
      >
        <Copy size={14} />
        {label}
      </button>
      {!readOnly && (
        <>
          <button
            type="button"
            onClick={handleEditLabel}
            className="rounded p-1 text-muted-foreground hover:bg-muted hover:text-foreground"
            aria-label={t('templateButton.editLabel')}
            title={t('templateButton.editLabel')}
          >
            <Edit2 size={12} />
          </button>
          <button
            type="button"
            onClick={handleCaptureTemplate}
            className="text-xs text-muted-foreground hover:text-foreground"
            title={t('templateButton.captureHint')}
          >
            {t('templateButton.capture')}
          </button>
        </>
      )}
      {props.children}
    </PlateElement>
  );
}

const templateButtonPlugin = createPlatePlugin({
  key: 'template_button',
  node: {
    isElement: true,
    isVoid: true,
  },
}).withComponent(TemplateButtonElement);

export const TemplateButtonKit = [templateButtonPlugin];
