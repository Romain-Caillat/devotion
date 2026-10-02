# Passkeys and new-device approval

Devotion signs people in with **passkeys**: a key pair kept by Face ID /
Touch ID / Windows Hello, or by a security key such as a YubiKey. The
server only stores the public half. Every use requires **user
verification** (the biometric or the key's PIN, not a mere touch).

## Configuration

| Variable | Default | Meaning |
| --- | --- | --- |
| `DEVOTION_WEBAUTHN_ORIGINS` | `DEVOTION_FRONTEND_ORIGIN`, else the first `ALLOWED_ORIGINS` entry | Comma-separated origins the app is opened from (`https://devotion.example.org`). |
| `DEVOTION_WEBAUTHN_RP_ID` | the host of the first origin | The domain passkeys are bound to. Must be that host or a parent domain of every origin. |

- Browsers only offer passkeys in a secure context: an `https://`
  address, or `localhost`. A plain `http://192.168.x.y` address cannot
  use them, so it cannot create the owner account either.
- Passkeys are **bound to the RP id**. Moving the server to another
  domain means registering every passkey again: each account comes back
  through a recovery link (below). Pick the name once, see
  [Behind NetBird](install.md#behind-netbird).
- A configuration the server cannot use turns passkeys off with a
  warning in its log; the passkey routes then answer
  `404 PASSKEYS_UNAVAILABLE` and the setup screen says so.

## Flows

- **First start.** The setup code plus an email, then a passkey. The
  owner has no password; the browser used becomes a trusted device.
- **Sign in with a passkey.** No email: the authenticator says whose
  credential it is. Works on any device, without approval (a YubiKey
  plugged into a new computer, a passkey synced by iCloud Keychain).
- **New device, no passkey on it.** The device asks with an email and
  shows a four-digit number. Every trusted device of that account where
  Devotion is open shows the request, without the number: the owner
  types the number read on the new device. Three wrong numbers close
  the request (the new device can ask again); a guess wins 3 times in
  9 000. Approving then takes a fresh passkey check on the approving
  device and a choice:
  trusted (signs in as the owner) or restricted (sees only what is
  picked). Deny, expiry (5 minutes) or an unknown email give the new
  device nothing, and it cannot tell which. Restricted devices never
  see or approve requests. Asking is throttled per account and per
  address; every request, approval and denial is journaled.
- **In the iPhone app** (`access/sign-in-from-app`). The app's own
  page is not on the server's domain, so iOS will not offer the
  passkeys bound to it there. *Use a passkey* opens the system sign-in
  sheet (`ASWebAuthenticationSession`, ephemeral: no Safari cookie) on
  the server's `/app-sign-in`, where the passkey works:
  1. the app makes a secret and sends only its SHA-256
     (`challenge`, PKCE S256) plus a random `state`;
  2. the page signs in with the passkey through
     `POST /api/auth/app-sign-in`, which answers with a one-time code
     instead of a session (60 s, in memory, bound to the challenge);
  3. the page sends `devotion://app-sign-in?code=…&state=…`, an address
     it builds itself; only the sheet catches it (the app's
     `devotion://` link handler still accepts `open/…` only);
  4. the app checks `state` and trades code and secret at
     `POST /api/auth/app-sign-in/exchange` for its session (no cookie;
     the token goes to the keychain). A wrong secret spends the code.
  Same throttle as a passkey sign-in; the journal's `sign_in` says
  `"via": "app"`. The native side is `src-tauri/plugins/web-auth`.
  Another app on the phone could open the same page and catch a code:
  without the secret it is worth nothing, and the sheet names the app
  that asks. A native passkey inside the app would need Apple's paid
  developer program (Associated Domains) and a server Apple can reach.
- **Managing passkeys.** Sidebar → Passkeys: list, rename, remove, add.
  Adding a second passkey needs a fresh check with an existing one. The
  last passkey of an account cannot be removed.
- **Recovery link (last resort).** Whoever runs the server mints it:
  `devotion-server recover <email>`. Single use, 15 minutes, a new one
  voids the previous one. Opening it lets that browser register a new
  passkey; it is then signed in and becomes a trusted device. The
  secret is stored as an HMAC under `DEVOTION_TOKEN_HMAC_KEY`, so the
  command refuses to run without that key (it would hash with a
  different one than the server). Minting and use are journaled
  (`recovery_link_issued`, `recovery_link_used`).

There are no sign-in passwords. Calendar app passwords (CalDAV) are a
separate thing and stay: see [caldav](caldav.md).
