/**
 * access/register-devices — whether this browser is a paired restricted
 * device (a wall display). This is only a marker: the credential itself
 * is an HttpOnly cookie script never sees. Storage can be unavailable
 * (private window, blocked site data): every access is guarded, and a
 * missing marker simply means "not a device".
 */
const KEY = 'devotion.pairedDevice'

export interface PairedDevice {
  id: string
  name: string
}

export function getPairedDevice(): PairedDevice | null {
  try {
    const raw = localStorage.getItem(KEY)
    if (!raw) return null
    const parsed = JSON.parse(raw) as Partial<PairedDevice>
    return typeof parsed.id === 'string' && typeof parsed.name === 'string'
      ? { id: parsed.id, name: parsed.name }
      : null
  } catch {
    return null
  }
}

export function rememberPairedDevice(device: PairedDevice): void {
  try {
    localStorage.setItem(KEY, JSON.stringify(device))
  } catch {
    // Without storage the wall cannot tell it is a device after a
    // reload; the pairing itself still holds (the cookie).
  }
}

export function forgetPairedDevice(): void {
  try {
    localStorage.removeItem(KEY)
  } catch {
    // Nothing to forget.
  }
}
