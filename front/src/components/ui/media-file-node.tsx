'use client';


import type { TFileElement } from 'platejs';
import type { PlateElementProps } from 'platejs/react';

import { useMediaState } from '@platejs/media/react';
import { ResizableProvider } from '@platejs/resizable';
import { FileUp } from 'lucide-react';
import { PlateElement, useReadOnly, withHOC } from 'platejs/react';

import { useSignedFileUrl } from '@/lib/fileUrls';

import { Caption, CaptionTextarea } from './caption';
import type { FileEncryption } from '@/lib/crypto/files';
import { ProtectedFileView } from '@/features/protection/ProtectedFile';
import { useTranslation } from 'react-i18next';

export const FileElement = withHOC(
  ResizableProvider,
  function FileElement(props: PlateElementProps<TFileElement>) {
    const readOnly = useReadOnly();
    const { name, unsafeUrl } = useMediaState();
    const href = useSignedFileUrl(unsafeUrl);
    const { t } = useTranslation('editor');
    // access/enforce-encryption-tiers — a protected attachment: the node
    // holds the hint and the public header, the bytes are ciphertext.
    const encryption = (props.element as { encryption?: FileEncryption }).encryption;

    if (encryption) {
      return (
        <PlateElement className="my-px rounded-sm" {...props}>
          <ProtectedFileView name={name ?? ''} encryption={encryption} href={href} />
          {props.children}
        </PlateElement>
      );
    }

    return (
      <PlateElement className="my-px rounded-sm" {...props}>
        <a
          className="group relative m-0 flex cursor-pointer items-center rounded px-0.5 py-[3px] hover:bg-muted"
          contentEditable={false}
          download={name}
          href={href}
          rel="noopener noreferrer"
          role="button"
          target="_blank"
        >
          <div className="flex items-center gap-1 p-1">
            <FileUp className="size-5" />
            <div>{name}</div>
          </div>

          <Caption align="left">
            <CaptionTextarea
              className="text-left"
              readOnly={readOnly}
              placeholder={t('media.captionPlaceholder')}
            />
          </Caption>
        </a>
        {props.children}
      </PlateElement>
    );
  }
);
