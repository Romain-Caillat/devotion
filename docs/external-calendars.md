# External calendars

`calendar-server/ingest-external-calendars` — read-only subscriptions to
calendars kept elsewhere (Google, iCloud, Outlook, any ICS feed), shown
in the global calendar next to the databases' dates.

## What the user sees

The calendar page has an **External calendars** button. The user pastes
a name and an ICS or `webcal://` address (Google: *Settings → the
calendar → Secret address in iCal format*; iCloud: *Share → Public
calendar*). The server fetches it at once: an address that does not
answer with a calendar is refused with the reason. Its events then show
in their own colour, the legend saying `Name (external)`. A click shows
the details (when, where, which calendar) and says it is read-only;
nothing opens as a page, nothing can be dragged, and an external
calendar is never offered as a place to create an entry. An all-day
event covering several days shows on each of them; a timed event shows
on the reader's local day.

The dialog lists each subscription by its **host only**, with its event
count, last update and, when the last fetch failed, why. *Refresh*
fetches it now; *Remove* deletes it and its events.

## Storage and permissions

Two tables (migration `031_external_calendars.sql`), not blocks:

- `external_calendars` — owner (`user_id`, cascade on user delete),
  name, address, last attempt / success, last error, event count.
- `external_events` — occurrences, recurring events already expanded.

Why not entries of a read-only database: they would have to be made
read-only on every block write path (generic PATCH, values, properties,
views, move, duplicate, trash, import, GraphQL, CalDAV), fed through the
semantic index lock order at each sync, and the secret address would
travel with block properties into share links, export, history and
GraphQL. A dedicated table keeps the global calendar a plain merge and
the permission model trivial:

- routes `/api/external-calendars*` are private (not on `is_public`),
  hidden from restricted devices (`device_route` → 404), and user-only
  (`Access::user_id`: share-link guests get 401);
- a subscription is seen, refreshed and removed by its owner only;
  another user's id answers 404 like an unknown one. It is not shared
  with the household.

## The address is a secret

A Google "secret address" is a bearer credential. So:

- no response carries it: lists return the host, extracted in SQL;
- it is sent in a request body only (never a query string, which the
  trace log records), and the create body has no `Debug` output;
- fetch errors are typed (`outbound_http::FetchError`) and their text
  never contains the address; transport errors are logged with
  `reqwest::Error::without_url`;
- it is stored in plain text in the database, hence in backups
  (encrypted with the backup passphrase), not in the export.

## Fetching

`services/outbound_http.rs::fetch_public`, shared with the link preview's
address check:

- `http`, `https` only (`webcal(s)://` is rewritten to `https://`); no
  user name or password in the address;
- the host is resolved, every address must be public (no loopback,
  private, link-local incl. cloud metadata, CGNAT, unique-local,
  IPv4-mapped private…), and the checked addresses are pinned to the
  connection so a second DNS answer cannot point elsewhere;
- redirects are followed by hand, at most 5, each hop checked again;
- proxy settings from the environment are ignored;
- 5 MB at most (counted after decompression), 20 s for the whole fetch.

`DEVOTION_EXTERNAL_CALENDARS_ALLOW_PRIVATE=true` lifts the address check
(a calendar server on the local network). The scheduler checks every
minute and refreshes calendars whose last attempt is older than
`DEVOTION_EXTERNAL_CALENDARS_REFRESH_MINUTES` (default 30, at least 5),
one at a time. A failed fetch keeps the previous events.

## Parsing and recurrence

`services/ics_feed.rs` reads each `VEVENT` (UID, summary, location,
start, end or duration, `RRULE`, `RDATE`, `EXDATE`, `RECURRENCE-ID`,
cancellation). Recurrences are expanded with the `rrule` crate from a
year back to two years ahead at each fetch (2 000 occurrences per
series, 20 000 per calendar). Overrides replace the occurrence they name;
cancelled ones remove it.

Time zones: IANA `TZID`s (also behind a `/mozilla.org/…/` prefix) and
the common Windows names are honoured, daylight saving included. A
floating time or an unknown zone is read as UTC. All-day events sit at
UTC midnight, like date values elsewhere.

## Limits

20 subscriptions per user; one read covers 400 days and 3 000 events at
most. External events are not in the CalDAV feed, the cross-database
query, the dashboard widgets or the search.
