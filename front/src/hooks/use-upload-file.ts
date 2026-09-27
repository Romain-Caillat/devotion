import * as React from 'react'
import { toast } from 'sonner'
import { uploadFile as apiUploadFile, fileUrl, type FileMetadata } from '@/lib/api'
import { i18n } from '@/i18n'
import { apiErrorText } from '@/lib/errorMessages'
import { rememberUploadedFile } from '@/lib/fileUrls'

export interface UploadedFile {
  key: string
  url: string
  name: string
  size: number
  type: string
}

interface UseUploadFileProps {
  onUploadComplete?: (file: UploadedFile) => void
  onUploadError?: (error: unknown) => void
}

/**
 * React hook for uploading a file to the Devotion backend (/api/files/upload).
 * Returns the upload state and a trigger function compatible with Plate's
 * media upload handler signature.
 */
export function useUploadFile({ onUploadComplete, onUploadError }: UseUploadFileProps = {}) {
  const [uploadedFile, setUploadedFile] = React.useState<UploadedFile>()
  const [uploadingFile, setUploadingFile] = React.useState<File>()
  const [progress, setProgress] = React.useState<number>(0)
  const [isUploading, setIsUploading] = React.useState(false)

  async function uploadThing(file: File): Promise<UploadedFile | undefined> {
    setIsUploading(true)
    setUploadingFile(file)
    setProgress(10)

    try {
      const metadata: FileMetadata = await apiUploadFile(file)
      setProgress(100)
      rememberUploadedFile(metadata.id, metadata.signedUrl, metadata.signedUrlExpiresAt)
      const result: UploadedFile = {
        key: metadata.id,
        url: fileUrl(metadata.id),
        name: metadata.filename,
        size: metadata.sizeBytes,
        type: metadata.mimeType,
      }
      setUploadedFile(result)
      onUploadComplete?.(result)
      return result
    } catch (error) {
      const message = apiErrorText(error, i18n.t('errors:upload.failed'))
      toast.error(message, { duration: Infinity })
      onUploadError?.(error)
      return undefined
    } finally {
      setProgress(0)
      setIsUploading(false)
      setUploadingFile(undefined)
    }
  }

  return {
    isUploading,
    progress,
    uploadedFile,
    uploadFile: uploadThing,
    uploadingFile,
  }
}
