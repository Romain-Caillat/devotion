import { useRef, useState } from 'react'
import { ImagePlus, Upload, X } from 'lucide-react'
import { uploadFile, fileUrl } from '@/lib/api'
import { useTranslation } from 'react-i18next'
import { apiErrorMessage } from '@/lib/errorMessages'
import { rememberUploadedFile, useSignedFileUrl } from '@/lib/fileUrls'
import { toast } from 'sonner'

interface PageCoverProps {
  /** The page the cover belongs to: its readers may see the image. */
  pageId: string
  cover: string | null
  onChange: (coverUrl: string | null) => void
  /** The image alone, no way to change it. */
  readOnly?: boolean
}

/**
 * Clickable hero cover area above the page title.
 * When no cover is set, shows an "Add cover" button on hover.
 * When a cover is set, shows the image with a Change/Remove overlay on hover.
 */
export function PageCover({ pageId, cover, onChange, readOnly = false }: PageCoverProps) {
  const coverSrc = useSignedFileUrl(cover, pageId)
  const [uploading, setUploading] = useState(false)
  const { t } = useTranslation(['editor', 'common'])
  const fileInputRef = useRef<HTMLInputElement>(null)

  const handleUploadClick = () => {
    fileInputRef.current?.click()
  }

  const handleFileChange = async (e: React.ChangeEvent<HTMLInputElement>) => {
    const file = e.target.files?.[0]
    if (!file) return
    if (!file.type.startsWith('image/')) {
      toast.error(t('cover.notAnImage'))
      return
    }
    setUploading(true)
    try {
      const metadata = await uploadFile(file)
      rememberUploadedFile(metadata.id, metadata.signedUrl, metadata.signedUrlExpiresAt)
      onChange(fileUrl(metadata.id))
      toast.success(t('cover.uploaded'))
    } catch (err) {
      toast.error(apiErrorMessage(err, 'editor') ?? t('cover.uploadFailed'), { duration: Infinity })
    } finally {
      setUploading(false)
      if (fileInputRef.current) fileInputRef.current.value = ''
    }
  }

  const handleRemove = () => {
    onChange(null)
  }

  if (readOnly) {
    if (!cover) return null
    return (
      <div className="h-48 overflow-hidden rounded-md">
        <img src={coverSrc} alt="" className="h-full w-full object-cover" />
      </div>
    )
  }

  if (!cover) {
    return (
      <div className="group relative h-8">
        <button
          type="button"
          onClick={handleUploadClick}
          disabled={uploading}
          className="absolute left-0 top-0 flex items-center gap-1.5 rounded-md px-2 py-1 text-xs text-muted-foreground opacity-0 transition-opacity group-hover:opacity-100 pointer-coarse:opacity-100 hover:bg-muted disabled:opacity-50"
        >
          <ImagePlus size={14} />
          {uploading ? t('cover.uploading') : t('cover.add')}
        </button>
        <input
          ref={fileInputRef}
          type="file"
          accept="image/*"
          onChange={handleFileChange}
          className="hidden"
        />
      </div>
    )
  }

  return (
    <div className="group relative h-48 overflow-hidden rounded-md">
      <img src={coverSrc} alt="" className="h-full w-full object-cover" />
      <div className="absolute right-2 top-2 flex items-center gap-1 opacity-0 transition-opacity group-hover:opacity-100 pointer-coarse:opacity-100">
        <button
          type="button"
          onClick={handleUploadClick}
          disabled={uploading}
          className="flex items-center gap-1 rounded-md bg-background/90 px-2 py-1 text-xs backdrop-blur hover:bg-background disabled:opacity-50"
        >
          <Upload size={12} />
          {uploading ? t('cover.uploading') : t('cover.change')}
        </button>
        <button
          type="button"
          onClick={handleRemove}
          className="flex items-center gap-1 rounded-md bg-background/90 px-2 py-1 text-xs backdrop-blur hover:bg-background"
        >
          <X size={12} />
          {t('common:actions.remove')}
        </button>
      </div>
      <input
        ref={fileInputRef}
        type="file"
        accept="image/*"
        onChange={handleFileChange}
        className="hidden"
      />
    </div>
  )
}
