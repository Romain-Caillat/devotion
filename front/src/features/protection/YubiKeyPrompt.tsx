import { useRef, useSyncExternalStore } from 'react'
import { useTranslation } from 'react-i18next'
import { Button } from '@/components/ui/button'
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from '@/components/ui/dialog'
import { Input } from '@/components/ui/input'
import { yubiKeyPrompt } from '@/lib/nativeUnlock'

/**
 * access/unlock-in-installed-app — what the browser would show for a
 * security key, in the Mac app: the PIN, then "touch the key". Mounted
 * once, at the root. The PIN goes straight to the key, never into state.
 */
export function YubiKeyPrompt() {
  const { t } = useTranslation(['protection', 'common'])
  const prompt = useSyncExternalStore(yubiKeyPrompt.subscribe, yubiKeyPrompt.get)
  const pinField = useRef<HTMLInputElement>(null)
  if (!prompt) return null
  return (
    <Dialog open onOpenChange={(open) => !open && prompt.step === 'pin' && prompt.cancel()}>
      <DialogContent showCloseButton={prompt.step === 'pin'} initialFocus={pinField}>
        <DialogHeader>
          <DialogTitle>{t('yubikeyPrompt.title')}</DialogTitle>
          <DialogDescription>
            {prompt.step === 'touch'
              ? t('yubikeyPrompt.touch')
              : prompt.touchIdFailed
                ? t('yubikeyPrompt.afterTouchId')
                : t('yubikeyPrompt.plugIn')}
          </DialogDescription>
        </DialogHeader>
        {prompt.step === 'pin' && (
          <form
            className="flex flex-col gap-4"
            onSubmit={(e) => {
              e.preventDefault()
              // A React event crosses the portal: an enclosing form must not submit.
              e.stopPropagation()
              const pin = String(new FormData(e.currentTarget).get('pin') ?? '')
              if (pin) prompt.submit(pin)
            }}
          >
            <label className="flex flex-col gap-1">
              <span className="font-medium">{t('yubikeyPrompt.pin')}</span>
              <Input name="pin" type="password" autoComplete="off" ref={pinField} required />
            </label>
            <DialogFooter>
              <Button type="button" variant="ghost" onClick={prompt.cancel}>
                {t('common:actions.cancel')}
              </Button>
              <Button type="submit">{t('yubikeyPrompt.submit')}</Button>
            </DialogFooter>
          </form>
        )}
      </DialogContent>
    </Dialog>
  )
}
