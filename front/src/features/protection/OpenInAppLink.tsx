import { useTranslation } from 'react-i18next'
import { Popover, PopoverContent, PopoverTrigger } from '@/components/ui/popover'
import { appLinkFor, openAppLink } from '@/lib/appLink'
import { cn } from '@/lib/utils'

/**
 * access/enforce-encryption-tiers — "Ouvrir dans l'application", in the
 * browser, on a YubiKey field or file (it never opens there). The click
 * fires the app's address for the page on screen, and shows why: the
 * browser cannot tell whether the app is installed, so the explanation
 * stays for when nothing opens. On a page a link cannot name, only the
 * explanation shows.
 */
export function OpenInAppLink({ className }: { className?: string }) {
  const { t } = useTranslation('protection')
  const href = typeof window === 'undefined' ? null : appLinkFor(window.location.pathname)

  return (
    <Popover>
      <PopoverTrigger
        className={cn('rounded px-1.5 py-0.5 text-xs text-primary hover:underline pointer-coarse:min-h-11', className)}
        onClick={() => {
          if (href) openAppLink(href)
        }}
      >
        {t('value.openInApp')}
      </PopoverTrigger>
      <PopoverContent className="w-72 space-y-2 text-xs">
        <p>{t('value.openInAppDetail')}</p>
        {href && <p className="text-muted-foreground">{t('value.openInAppMissing')}</p>}
      </PopoverContent>
    </Popover>
  )
}
