/**
 * access/enforce-encryption-tiers — byte helpers for the crypto module.
 * Everything binary crosses the wire as unpadded base64url, like the
 * WebAuthn JSON (`lib/webauthn.ts`).
 */
import { base64urlToBuffer, bufferToBase64url } from '../webauthn'

/** A byte array WebCrypto accepts as `BufferSource` in every TS lib. */
export type Bytes = Uint8Array<ArrayBuffer>

export function b64url(bytes: Uint8Array): string {
  return bufferToBase64url(bytes)
}

export function fromB64url(value: string): Bytes {
  return new Uint8Array(base64urlToBuffer(value))
}

export function utf8(text: string): Bytes {
  return new TextEncoder().encode(text) as Bytes
}

export function fromUtf8(bytes: Uint8Array): string {
  return new TextDecoder('utf-8', { fatal: true }).decode(bytes)
}

export function randomBytes(n: number): Bytes {
  const out = new Uint8Array(n)
  crypto.getRandomValues(out)
  return out
}

export function concat(...parts: Uint8Array[]): Bytes {
  const out = new Uint8Array(parts.reduce((n, p) => n + p.length, 0))
  let at = 0
  for (const p of parts) {
    out.set(p, at)
    at += p.length
  }
  return out
}

/** A copy that owns a plain `ArrayBuffer` (for WebCrypto). */
export function own(bytes: Uint8Array): Bytes {
  return new Uint8Array(bytes)
}

/** Overwrite a buffer that held key material (best effort in JS). */
export function wipe(bytes: Uint8Array | null | undefined): void {
  bytes?.fill(0)
}
