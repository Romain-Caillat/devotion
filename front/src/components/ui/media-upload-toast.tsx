'use client';

import * as React from 'react';

import { PlaceholderPlugin, UploadErrorCode } from '@platejs/media/react';
import { usePluginOption } from 'platejs/react';
import { useTranslation } from 'react-i18next';
import { toast } from 'sonner';

export function MediaUploadToast() {
  useUploadErrorToast();

  return null;
}

const useUploadErrorToast = () => {
  const uploadError = usePluginOption(PlaceholderPlugin, 'error');
  const { t } = useTranslation('editor');

  React.useEffect(() => {
    if (!uploadError) return;

    const { code, data } = uploadError;
    const files = () => data.files.map((f: File) => f.name).join(', ');

    switch (code) {
      case UploadErrorCode.INVALID_FILE_SIZE: {
        toast.error(t('upload.invalidSize', { files: files() }));
        break;
      }
      case UploadErrorCode.INVALID_FILE_TYPE: {
        toast.error(t('upload.invalidType', { files: files() }));
        break;
      }
      case UploadErrorCode.TOO_LARGE: {
        toast.error(t('upload.tooLarge', { files: files(), max: data.maxFileSize }));
        break;
      }
      case UploadErrorCode.TOO_LESS_FILES: {
        toast.error(t('upload.tooFew', { count: data.minFileCount, type: data.fileType }));
        break;
      }
      case UploadErrorCode.TOO_MANY_FILES: {
        toast.error(
          data.fileType
            ? t('upload.tooManyOfType', { count: data.maxFileCount, type: data.fileType })
            : t('upload.tooMany', { count: data.maxFileCount })
        );
        break;
      }
    }
  }, [uploadError, t]);
};
