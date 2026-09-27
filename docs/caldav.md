# CalDAV — databases as calendars

`calendar-server/serve-caldav`. Every database with a Date column is
served as a **read-only** calendar that phone and desktop calendar apps
(iOS/macOS Calendar, DAVx⁵ on Android, Thunderbird) can subscribe to.
People databases are also served as address books, on the same server
address and app passwords: see `docs/carddav.md`.

## Connecting an app

In the sidebar, **Calendar apps** shows the three things an app asks for:

| Field    | Value                                         |
|----------|-----------------------------------------------|
| Server   | `https://<your host>/dav/`                    |
| Username | the account email                             |
| Password | an **app password** created in that dialog    |

App passwords are per app, shown once, revocable one by one. They cannot
sign in to the web app (accounts have no password there: passkeys only);
guessed passwords and session tokens are refused over CalDAV.

## What is exposed

- One calendar per (database, Date column). With several Date columns
  the calendar name is `Database · Column`.
- One event per entry whose cell is filled; the event title is the entry
  title. Nothing else leaves the server (no other cells, no relations,
  no computed columns).
- A cell at exactly midnight UTC — what the date picker stores for a
  picked day — is an **all-day** event on that day, in every time zone.
  Any other value is a timed event (one hour), sent in UTC so the app
  shows it in the device's zone.
- Each user sees exactly the databases and entries they may read in the
  app, shared ones included. Anything else answers 404, like a missing
  resource.
- Writes (create, edit, delete an event) answer 403.

## Protocol surface

| Path | Resource |
|------|----------|
| `/.well-known/caldav` | 301 → `/dav/` (RFC 6764) |
| `/dav/` | service root (`current-user-principal`) |
| `/dav/principals/{user}/` | principal (`calendar-home-set`) |
| `/dav/calendars/{user}/` | calendar home |
| `/dav/calendars/{user}/{database}.{column}/` | calendar (`getctag`) |
| `/dav/calendars/{user}/{database}.{column}/{entry}.ics` | event (`getetag`) |

Methods: `OPTIONS`, `PROPFIND` (Depth 0/1), `REPORT` (`calendar-query`
with time-range, `calendar-multiget`), `GET` (one event, or the whole
calendar as one `.ics`). `sync-collection` is not offered; clients poll
`getctag`.

## Deployment

The DAV routes live **outside `/api`**. A reverse proxy in front of the
server must forward `/dav/` and `/.well-known/caldav` to the backend, not
only `/api/`, and must pass the `Authorization` header and the WebDAV
methods (`PROPFIND`, `REPORT`) through unchanged. Serve it over HTTPS:
Basic credentials travel with every request.

## Security notes

- The middleware lets `/dav` through without an identity **only** because
  the handler authenticates every request itself
  (`middleware::auth::is_self_authenticated`), then filters every read
  through `Access` for that user.
- App passwords are 32 random bytes, stored as HMAC-SHA256 with
  `DEVOTION_TOKEN_HMAC_KEY`, like session tokens. Restoring a backup
  under another key invalidates them (apps must get a new password).
