'use client';


import { MessageSquareTextIcon } from 'lucide-react';
import { useEditorRef } from 'platejs/react';

import { commentPlugin } from '@/components/editor/plugins/comment-kit';

import { ToolbarButton } from './toolbar';
import { useTranslation } from 'react-i18next';

export function CommentToolbarButton() {
  const editor = useEditorRef();
  const { t } = useTranslation('editor');

  return (
    <ToolbarButton
      onClick={() => {
        editor.getTransforms(commentPlugin).comment.setDraft();
      }}
      data-plate-prevent-overlay
      tooltip={t('toolbar.comment')}
    >
      <MessageSquareTextIcon />
    </ToolbarButton>
  );
}
