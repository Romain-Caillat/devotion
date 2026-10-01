-- access/enforce-encryption-tiers — how each passkey is reached, kept from
-- its registration, so the server itself can refuse to store a copy of the
-- YubiKey key behind a passkey known not to be a YubiKey (Face ID, Touch
-- ID, a phone used by QR code, a synced passkey).
--
-- Everything here is what the browser and the authenticator REPORTED.
-- With the "none" attestation Devotion asks for, nothing in it is signed
-- by a trusted manufacturer key: an honest browser reports it truthfully,
-- a hostile client can say anything. The check it feeds stops an honest
-- mistake, not an attacker.
--
-- NULL = not reported, which is the case of every passkey registered
-- before this migration (the browser was never asked): the server then
-- accepts as it did before, and only the client's own checks apply.
--
-- - `attachment`: `platform` (this device's own authenticator) or
--   `cross-platform` (a security key, or a phone reached by QR code).
-- - `transports`: `usb`, `nfc`, `ble`, `internal`, `hybrid`...
-- - `aaguid`: the authenticator model, when the browser did not blank it
--   (an all-zero AAGUID is stored as NULL).
-- - `backup_eligible`: the authenticator said this credential may be
--   synced between devices (WebAuthn BE flag). A YubiKey never sets it.
ALTER TABLE passkeys
  ADD COLUMN attachment      TEXT CHECK (attachment IN ('platform', 'cross-platform')),
  ADD COLUMN transports      TEXT[],
  ADD COLUMN aaguid          UUID,
  ADD COLUMN backup_eligible BOOLEAN;

-- The BE flag was already recorded inside the stored webauthn-rs credential
-- (`passkey.cred.backup_eligible`) of passkeys registered before: recover
-- it. Rows without it stay NULL (unknown).
UPDATE passkeys
   SET backup_eligible = (passkey -> 'cred' ->> 'backup_eligible')::BOOLEAN
 WHERE jsonb_typeof(passkey -> 'cred' -> 'backup_eligible') = 'boolean';

-- A household member's passkey waits in their invitation until it is
-- approved (migration 034): its connection waits with it.
ALTER TABLE household_invitations ADD COLUMN passkey_connection JSONB;
