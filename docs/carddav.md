# CardDAV — people databases as address books

`calendar-server/serve-carddav`. Every **people database** is served as
an address book that phone and desktop contacts apps (iOS/macOS
Contacts, DAVx⁵ on Android, Thunderbird) can sync, in both directions:
a contact added, edited or deleted on the phone is added, edited or
trashed in Devotion.

It shares everything with CalDAV (`docs/caldav.md`): the same server
address, the same app passwords, the same access rules.

## Which databases are address books

Calendars pick databases by column type (a Date column). There is no
Email or Phone column type, so address books pick them by **column
name**: a database is an address book when it has a **Text** column
named like an email or a phone number. Case, accents and punctuation do
not matter, and a suffix is allowed ("Email pro", "Téléphone mobile").

| Role      | Column type | Names recognised                                                        |
|-----------|-------------|-------------------------------------------------------------------------|
| Email     | Text        | Email, E-mail, Mail, Courriel, Adresse email (+ any suffix)             |
| Phone     | Text        | Phone, Téléphone, Tel, Mobile, Portable, Cell, GSM (+ any suffix)       |
| Address   | Text        | Address, Adresse, Adresse postale (+ any suffix)                        |
| Birthday  | Date        | Birthday, Birth date, Date of birth, Anniversaire, Date de naissance    |
| Note      | Text        | Note(s), Comment(s), Commentaire(s)                                     |
| First name| Text        | First name, Given name, Prénom                                          |
| Last name | Text        | Last name, Family name, Surname, Nom, Nom de famille                    |

One address book per database (named after it), one contact per entry.

## Mapping

| vCard | Devotion |
|-------|----------|
| `FN`  | entry title |
| `N`   | First/Last name columns; without them, the title split on its last space |
| `EMAIL` | every Email column, in column order (the app's preferred address goes first) |
| `TEL` | every Phone column |
| `ADR` | every Address column (the whole text as the street; components joined by ", " on the way in) |
| `BDAY` | the Birthday column (a birthday without a year is ignored and keeps the stored date) |
| `NOTE` | the Note column |
| `UID` | the UID the app sent; `urn:uuid:{entry id}` for entries made in Devotion |
| `REV` | when the entry last changed |

Served as vCard 3.0 (what Apple Contacts speaks), or 4.0 when the app
asks for it. Both are accepted on upload.

**Lossy by design.** Only the fields above are kept. A photo, a company
or a fourth phone number typed on the phone is dropped (extra values
beyond the number of matching columns too), and disappears from the
phone at the next sync. Add a column to keep one more.

Writing a contact from the phone overwrites **only the mapped columns**:
a mapped column the contact no longer carries is emptied, every other
cell of the entry is left as it was. The title is recorded in the page
history like any edit. A deleted contact goes to the trash.

## Connecting an app

Same three fields as calendars (sidebar, **Calendar apps**):

| Field    | Value                                  |
|----------|----------------------------------------|
| Server   | `https://<your host>/dav/`             |
| Username | the account email                      |
| Password | an **app password** created there      |

- **iPhone / iPad**: Settings → Apps → Contacts → Contacts Accounts →
  Add Account → Other → **Add CardDAV Account**. Server `<your host>`
  (discovery finds `/dav/`), then the email and the app password.
- **macOS**: Contacts → Settings → Accounts → **+** → Other Contacts
  Account → **CardDAV**, account type *Manual*: user name, app password,
  server address `https://<your host>/dav/`.
- **Android (DAVx⁵)**: add an account "with URL and user name", URL
  `https://<your host>/dav/`. DAVx⁵ finds calendars and address books in
  one account.

Apple Contacts has been seen to show only **one** address book per
account (not verified against this server). With several people
databases, check which one shows up; a database per account is the
workaround.

## Protocol surface

| Path | Resource |
|------|----------|
| `/.well-known/carddav` | 301 → `/dav/` (RFC 6764) |
| `/dav/principals/{user}/` | principal (`addressbook-home-set`) |
| `/dav/addressbooks/{user}/` | address book home |
| `/dav/addressbooks/{user}/{database}/` | address book (`getctag`) |
| `/dav/addressbooks/{user}/{database}/{name}` | contact (`getetag`) |

Methods: `OPTIONS`, `PROPFIND` (Depth 0/1), `REPORT`
(`addressbook-multiget`; `addressbook-query` returns every contact,
filters are not evaluated), `GET` (one contact, or the whole book as one
`.vcf`), `PUT` (create or overwrite; `If-Match` / `If-None-Match: *`
honoured, 412 otherwise), `DELETE` (`If-Match` honoured).
`sync-collection` is not offered; apps poll `getctag`.

A new contact keeps the file name the app chose (`ABCD-1234.vcf`,
stored with the entry, compared after percent-decoding); contacts made
in Devotion are `{entry id}.vcf`. A PUT answers without an ETag because
what is stored is not what was sent: the app fetches it back.

## Access

- Each user sees exactly the people databases and entries they may read
  in the app. Anything else answers 404, like a missing resource, writes
  included.
- Adding, editing or deleting a contact needs the Editor role on the
  database, as in the app. A viewer can sync read-only (the app is told
  so through `current-user-privilege-set`); their writes answer 403.
- Authentication, throttling and app-password storage are CalDAV's:
  see `docs/caldav.md`, *Security notes*.

## Deployment

A reverse proxy must forward `/.well-known/carddav` too (the bundled
`deploy/Caddyfile` does), pass `PUT` and `DELETE`, and accept request
bodies up to 4 MiB (a contact with a photo).
