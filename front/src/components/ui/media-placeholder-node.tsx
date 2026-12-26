'use client';

import * as React from 'react';

import type { TPlaceholderElement } from 'platejs';
import type { PlateElementProps } from 'platejs/react';

import {
  PlaceholderPlugin,
  PlaceholderProvider,
} from '@platejs/media/react';
import { AudioLines, FileUp, Film, ImageIcon, Loader2Icon } from 'lucide-react';
import { KEYS } from 'platejs';
import { PlateElement, useEditorPlugin, useReadOnly, withHOC } from 'platejs/react';
import { useFilePicker } from 'use-file-picker';

import { cn } from '@/lib/utils';
import { useUploadFile } from '@/hooks/use-upload-file';
import { useTranslation } from 'react-i18next';
import type { ParseKeys, TFunction } from 'i18next';
import { formatNumber } from '@/lib/format';
import { ProtectFileDialog } from '@/features/protection/ProtectedFile';
import { Lock } from 'lucide-react';

const CONTENT: Record<
  string,
  {
    accept: string[];
    contentKey: ParseKeys<'editor'>;
    icon: React.ReactNode;
  }
> = {
  [KEYS.audio]: {
    accept: ['audio/*'],
    contentKey: 'media.addAudio',
    icon: <AudioLines />,
  },
  [KEYS.file]: {
    accept: ['*'],
    contentKey: 'media.addFile',
    icon: <FileUp />,
  },
  [KEYS.img]: {
    accept: ['image/*'],
    contentKey: 'media.addImage',
    icon: <ImageIcon />,
  },
  [KEYS.video]: {
    accept: ['video/*'],
    contentKey: 'media.addVideo',
    icon: <Film />,
  },
};

export const PlaceholderElement = withHOC(
  PlaceholderProvider,
  function PlaceholderElement(props: PlateElementProps<TPlaceholderElement>) {
    const { editor, element } = props;
    const readOnly = useReadOnly();

    const { api } = useEditorPlugin(PlaceholderPlugin);
    const { t } = useTranslation('editor');

    const { isUploading, progress, uploadedFile, uploadFile, uploadingFile } =
      useUploadFile();

    const loading = isUploading && uploadingFile;

    const currentContent = CONTENT[element.mediaType];

    const isImage = element.mediaType === KEYS.img;

    const imageRef = React.useRef<HTMLImageElement>(null);
    // access/enforce-encryption-tiers — "Protéger un fichier…".
    const [protecting, setProtecting] = React.useState(false);
    const { t: tp } = useTranslation('protection');

    const { openFilePicker } = useFilePicker({
      accept: currentContent.accept,
      multiple: true,
      onFilesSelected: ({ plainFiles: updatedFiles }) => {
        const firstFile = updatedFiles[0];
        const restFiles = updatedFiles.slice(1);

        replaceCurrentPlaceholder(firstFile);

        if (restFiles.length > 0) {
          editor.getTransforms(PlaceholderPlugin).insert.media(restFiles);
        }
      },
    });

    const replaceCurrentPlaceholder = React.useCallback(
      (file: File) => {
        void uploadFile(file);
        api.placeholder.addUploadingFile(element.id as string, file);
      },
      [api.placeholder, element.id, uploadFile]
    );

    React.useEffect(() => {
      if (!uploadedFile) return;

      const path = editor.api.findPath(element);
      if (!path) return;

      // Replace the placeholder node with the uploaded media node.
      // Note: we intentionally skip Plate's `editor.tf.withoutSaving` +
      // `updateUploadHistory` dance because our slash-menu insertions don't
      // tag the history batch with KEYS.placeholder, which causes those
      // helpers to crash. The undo stack is slightly less clean (two steps
      // instead of one), but the functional behavior is identical.
      const node = {
        children: [{ text: '' }],
        initialHeight: imageRef.current?.height,
        initialWidth: imageRef.current?.width,
        isUpload: true,
        name: element.mediaType === KEYS.file ? uploadedFile.name : '',
        placeholderId: element.id as string,
        type: element.mediaType!,
        url: uploadedFile.url,
      };

      editor.tf.removeNodes({ at: path });
      editor.tf.insertNodes(node, { at: path });

      api.placeholder.removeUploadingFile(element.id as string);
      // eslint-disable-next-line react-hooks/exhaustive-deps
    }, [uploadedFile, element.id]);

    // React dev mode will call React.useEffect twice
    const isReplaced = React.useRef(false);

    /** Paste and drop */
    React.useEffect(() => {
      if (isReplaced.current) return;

      isReplaced.current = true;
      const currentFiles = api.placeholder.getUploadingFile(
        element.id as string
      );

      if (!currentFiles) return;

      replaceCurrentPlaceholder(currentFiles);

      // eslint-disable-next-line react-hooks/exhaustive-deps
    }, [isReplaced]);

    // An empty slot: only someone who can fill it needs to see it.
    if (readOnly) return <PlateElement {...props} />;

    return (
      <PlateElement className="my-1" {...props}>
        {(!loading || !isImage) && (
          <div
            className={cn(
              'flex cursor-pointer select-none items-center rounded-sm bg-muted p-3 pr-9 hover:bg-primary/10'
            )}
            onClick={() => !loading && openFilePicker()}
            contentEditable={false}
          >
            <div className="relative mr-3 flex text-muted-foreground/80 [&_svg]:size-6">
              {currentContent.icon}
            </div>
            <div className="whitespace-nowrap text-muted-foreground text-sm">
              <div>
                {loading ? uploadingFile?.name : t(currentContent.contentKey)}
              </div>

              {loading && !isImage && (
                <div className="mt-1 flex items-center gap-1.5">
                  <div>{formatBytes(uploadingFile?.size ?? 0, t)}</div>
                  <div>–</div>
                  <div className="flex items-center">
                    <Loader2Icon className="mr-1 size-3.5 animate-spin text-muted-foreground" />
                    {progress ?? 0}%
                  </div>
                </div>
              )}
            </div>
          </div>
        )}

        {element.mediaType === KEYS.file && !loading && (
          <div contentEditable={false} className="mt-1">
            <button
              type="button"
              onClick={() => setProtecting(true)}
              className="inline-flex items-center gap-1 rounded px-2 py-1 text-xs text-muted-foreground hover:bg-muted pointer-coarse:min-h-11"
            >
              <Lock className="size-3" aria-hidden="true" />
              {tp('file.protect')}
            </button>
            <ProtectFileDialog
              open={protecting}
              onOpenChange={setProtecting}
              nodeType={KEYS.file}
              onUploaded={(node) => {
                const path = editor.api.findPath(element);
                if (!path) return;
                editor.tf.removeNodes({ at: path });
                editor.tf.insertNodes(node, { at: path });
              }}
            />
          </div>
        )}

        {isImage && loading && (
          <ImageProgress
            file={uploadingFile}
            imageRef={imageRef}
            progress={progress}
          />
        )}

        {props.children}
      </PlateElement>
    );
  }
);

export function ImageProgress({
  className,
  file,
  imageRef,
  progress = 0,
}: {
  file: File;
  className?: string;
  imageRef?: React.RefObject<HTMLImageElement | null>;
  progress?: number;
}) {
  const [objectUrl, setObjectUrl] = React.useState<string | null>(null);

  React.useEffect(() => {
    const url = URL.createObjectURL(file);
    setObjectUrl(url);

    return () => {
      URL.revokeObjectURL(url);
    };
  }, [file]);

  if (!objectUrl) {
    return null;
  }

  return (
    <div className={cn('relative', className)} contentEditable={false}>
      <img
        ref={imageRef}
        className="h-auto w-full rounded-sm object-cover"
        alt={file.name}
        src={objectUrl}
      />
      {progress < 100 && (
        <div className="absolute right-1 bottom-1 flex items-center space-x-2 rounded-full bg-black/50 px-1 py-0.5">
          <Loader2Icon className="size-3.5 animate-spin text-muted-foreground" />
          <span className="font-medium text-white text-xs">
            {Math.round(progress)}%
          </span>
        </div>
      )}
    </div>
  );
}

const SIZE_UNITS: ParseKeys<'editor'>[] = [
  'media.size.bytes',
  'media.size.kb',
  'media.size.mb',
  'media.size.gb',
  'media.size.tb',
];

/** "3 MB" / "3 Mo": a file size in the language on screen. */
function formatBytes(bytes: number, t: TFunction<'editor'>) {
  const i = bytes > 0 ? Math.min(Math.floor(Math.log(bytes) / Math.log(1024)), SIZE_UNITS.length - 1) : 0;
  return t(SIZE_UNITS[i], { size: formatNumber(Math.round(bytes / 1024 ** i)) });
}
