import { useCallback, useEffect, useRef } from 'react';
import { Plate, usePlateEditor } from 'platejs/react';
import type { Value } from 'platejs';

import { Editor, EditorContainer } from '@/components/ui/editor';
import { updateBlock } from '@/lib/api';
import { DevotionEditorKit } from './plate-editor-kit';

const AUTOSAVE_DELAY = 500;

const EMPTY_VALUE: Value = [
  { type: 'p', children: [{ text: '' }] },
];

interface PlateEditorProps {
  pageId: string;
  initialContent?: Value;
}

export function PlateEditor({ pageId, initialContent }: PlateEditorProps) {
  const saveTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const lastSavedRef = useRef<string>('');

  const editor = usePlateEditor({
    plugins: DevotionEditorKit,
    value: initialContent && initialContent.length > 0 ? initialContent : EMPTY_VALUE,
  });

  // Set initial saved state
  useEffect(() => {
    lastSavedRef.current = JSON.stringify(initialContent ?? []);
  }, []); // eslint-disable-line react-hooks/exhaustive-deps

  const handleChange = useCallback(
    ({ value }: { value: Value }) => {
      const serialized = JSON.stringify(value);
      if (serialized === lastSavedRef.current) return;

      if (saveTimerRef.current) clearTimeout(saveTimerRef.current);
      saveTimerRef.current = setTimeout(() => {
        updateBlock(pageId, { content: value })
          .then(() => {
            lastSavedRef.current = serialized;
          })
          .catch(() => {});
      }, AUTOSAVE_DELAY);
    },
    [pageId],
  );

  // Cleanup timer on unmount
  useEffect(() => {
    return () => {
      if (saveTimerRef.current) clearTimeout(saveTimerRef.current);
    };
  }, []);

  return (
    <Plate editor={editor} onChange={handleChange}>
      <EditorContainer>
        <Editor variant="default" aria-label="Page content editor" />
      </EditorContainer>
    </Plate>
  );
}
