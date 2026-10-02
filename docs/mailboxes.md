# Mailboxes

`capture/sync-mailboxes` — each person connects their own mailboxes;
the server keeps a read-only copy of the inbox and the sent folder, so
mails live in Devotion next to the rest, kept up to date without a
gesture.

## What the person sees

Settings › Mails: add a mailbox (address; the server is guessed for
Gmail, iCloud, Fastmail and OVH, typed otherwise), test the connection,
remove it. Each mailbox shows its mail count, the time of the last copy
and, when the last copy failed, why (password refused, server
unreachable…, never the password). *Synchronise* copies now.

The Mails screen lists recent mails (inbox and sent, per mailbox),
newest first, unread ones in bold, with a search field (every word must
appear in the subject, the people or the text, case and accents aside).
A mail opens **with its layout** in a sealed frame (`capture/read-mails-as-sent`):
embedded images (logos, signatures) shown, remote images only after
"Afficher les images" or for a sender the person trusts, fetched by the
server. "Texte seul" shows the text instead. Attachments open (PDF,
raster images) or save, read from the mailbox on click. Opening a mail
marks it read in Devotion; "Marquer comme non lu" undoes it. The
sidebar's Mails row counts the unread inbox mails.

From a mail: Répondre, Répondre à tous, Transférer; from the Mails
screen: Nouveau message (`capture/send-mails`, see *Sending*).

## The layout, and what can run in it

Three walls, none enough alone:

1. **Cleaned at copy time** (`services/mail/html.rs`, ammonia): no
   script, event handler, form, frame, object, embed, meta, base or link
   survives; `<style>` stays (layouts live there) but every `url(`,
   `image-set(`, `@import` and `expression(` is neutralised and
   backslashes dropped; links keep `http`, `https`, `mailto`, `tel`, open
   in a new tab, `rel="noopener noreferrer"`; relative URLs go. **No image
   address stays in the HTML**: an embedded image is `cid:<content-id>`,
   a remote one `cid:devotion-remote-<n>` with its address kept apart
   (`mails.remote_images`). Markup nested deeper than 1 000 is refused
   before parsing (the parser slows quadratically with nesting); a layout
   over 1 000 000 characters is not kept (the text still is).
2. **A frame sandboxed without `allow-scripts`** (`MailFrame.tsx`).
   `allow-same-origin` is there so the screen can measure the frame and
   place images: its safety rests entirely on scripts being off.
3. **The frame's own policy**: `default-src 'none'; img-src blob:;
   style-src 'unsafe-inline'; base-uri 'none'; form-action 'none'`. The
   screen moves every image address aside before the frame loads and
   places images as `blob:` addresses it fetched itself.

**Embedded images** come in one call per mail
(`GET /api/mails/{id}/inline-images`), read from the mailbox in one
login. An image the layout shows is not an attachment (no paperclip).
**Remote images** (`GET /api/mails/{id}/remote-images/{n}`): the server
fetches only the `n`-th address of that person's own mail, through the
`outbound_http` guard (public addresses only, 5 MB, 15 s, 3 redirects),
and answers only a real raster image (checked by its first bytes; SVG
refused). The sender sees the server, never the device; a refused or
dead image leaves its place empty. "Toujours pour cet expéditeur" is per
person (`mail_image_senders`).

**Attachments** (`GET /api/mails/{id}/attachments/{index}`): read from
the mailbox when clicked, up to 40 MB transfer-encoded, always served
`attachment`, `nosniff`, `CSP: sandbox`. The screen opens only PDF and
raster images in place; anything else (HTML, SVG, XML…) only saves: a
`blob:` page runs under the application's origin.

A wide layout (a 600 px newsletter on a phone) is scaled down to the
frame's width by a transform, so the frame's height stays exact.

## Connection

IMAP with an **app password** (Gmail, iCloud, Fastmail and OVH all
issue one). Microsoft mailboxes need Microsoft's own sign-in, not an app
password: not supported. Free mailboxes are not guessed (not connected
by the owner).

| Provider | Server (port 993) | Guessed from |
|---|---|---|
| Gmail | `imap.gmail.com` | `gmail.com`, `googlemail.com`, or a domain whose mail goes to Google (MX `*.google.com`) |
| iCloud | `imap.mail.me.com` | `icloud.com`, `me.com`, `mac.com`, or MX `*.mail.icloud.com` |
| Fastmail | `imap.fastmail.com` | `fastmail.com`, `fastmail.fm`, or MX `*.messagingengine.com` |
| OVH (MX Plan) | `imap.mail.ovh.net` | MX `*.mail.ovh.net` |

The MX lookup has a 4 s budget; without an answer the server is typed.

## Read-only, strictly

Sending (SMTP, see *Sending*) is the only write Devotion makes, with
one IMAP exception: for iCloud, appending the mail it sent to Sent
(`SentFiler`, see *Sending*). `services/mail/imap.rs` is the only IMAP code, and its session can send
LOGIN, LIST, EXAMINE, UID SEARCH, UID FETCH and LOGOUT, nothing else:

- folders are opened with **EXAMINE**, never SELECT: the server itself
  refuses any change in that state;
- every fetch reads with `BODY.PEEK[…]`, `RFC822.SIZE`, `INTERNALDATE`,
  `FLAGS` or `BODYSTRUCTURE`: nothing is marked read;
- STORE, EXPUNGE, MOVE, COPY, APPEND, DELETE are not reachable. The
  fake mailbox of the tests records every command, and the tests assert
  that none of those (nor a body fetch without PEEK) was ever sent.

A **read guard** (`services/mail/guard.rs`) sits under the session: as each
server response arrives it bounds the structural nesting (depth 64) and the
size (64 KB while only testing or opening a mailbox, 16 MB while copying),
skipping quoted strings and literal octets. Past either it refuses the
response. This stops a hostile server — a household member could point
Devotion at one — from crashing the process with a few kilobytes of deeply
nested parentheses (the structure parser recurses per `(` on a small stack)
or exhausting its memory with a half-gigabyte response.

## What is copied

- **First copy**: inbox and sent folder, the messages received in the
  last twelve months (`UID SEARCH SINCE`), by batches of 25, in
  ascending UID order. Each stored batch moves the folder's mark
  (`mailbox_folders.last_uid`) in the same transaction, so an
  interrupted copy resumes after the last stored message.
- **Then**: only UIDs above the mark. One message is never stored twice
  (unique on mailbox, folder, UIDVALIDITY, UID).
- **UIDVALIDITY changed** (the server renumbered the folder) or another
  sent folder: the folder's copied mails are deleted and it is copied
  again, in one transaction.
- **Sent folder**: the one the server marks `\Sent` (RFC 6154), else a
  usual name (`Sent`, `Sent Messages`, `Sent Items`, `[Gmail]/Messages
  envoyés`, `INBOX.Sent`, `Envoyés`…; names are decoded from modified
  UTF-7).
- **Bodies**: a message up to 256 KB is fetched whole; a larger one gives
  its header, its MIME structure and the first 256 KB of its text part
  only. Attachments are never downloaded. A large message's attachment
  names are decoded (encoded-words and RFC 2231 continuations) and their
  sizes are the decoded sizes, so they read like a small message's; a
  large text part read only in part is marked truncated.
- **A message the reader cannot parse is skipped, not fatal**: if a
  server returns a structure the parser rejects (a non-UTF-8 field, say),
  that one message is stepped over — the folder mark moves past it and the
  copy goes on — instead of the whole folder stalling behind it. The skip
  is logged (mailbox, folder, UID; never content).
- **Kept**: sender, recipients, cc, subject, date, Message-ID, a
  200-character snippet, the text (the `text/plain` part, else the HTML
  reduced to text; character sets decoded; invisible padding and blank
  runs dropped; 100 000 characters at most, `text_truncated` beyond),
  the cleaned layout (see above; a large message's HTML part is read up
  to 512 KB, `html_truncated` beyond), and for each attachment or
  embedded image its name, size, type, IMAP section, transfer encoding
  and Content-ID — never its content. A Date header that is out of range
  is dropped, so the mail falls back to its arrival date.
- **Computed once.** The message itself is not kept: a change to what is
  kept reaches copied mails only by a new copy (a migration sets every
  `last_uid` back to 0, as 050 and 051 did); `store_batch` then rewrites
  each mail in place, same id.
- **Read state** (`capture/mark-mails-read`): `seen` is the person's,
  `server_seen` the mailbox's `\Seen` as last read. A copy turns a mail
  read only when that flag went from unread to read (read elsewhere),
  never unread; each finished pass reads the flags of the 500 most
  recent mails still unread in the mailbox. Devotion never writes a
  flag.
- **Search** (`capture/search-mails`): `search_text`, a generated column
  of subject, people and text through `devotion_fold` (lowercase,
  `unaccent`), with a trigram index; the query goes through the same
  function, one `LIKE` per word, wildcards escaped.

Order: newest first by arrival date (the Date header when it is no more
than a day past the arrival), the UID in the microseconds so two mails of
one second keep distinct keys. The paging cursor (`next_before`) carries
the last mail's sort instant **and** its id, so a page boundary that falls
on two mails sharing the same instant keeps both instead of dropping one.

## Schedule

The scheduler wakes every minute, and at once when a mailbox is added.
A mailbox is copied every 5 minutes (`DEVOTION_MAILBOXES_REFRESH_MINUTES`,
at least 2), three mailboxes at a time, one copy at a time per mailbox
(a claim on the row, taken over after 15 minutes if a copy died, and
released when the server starts: it is a single process). A copy asked
from the screen runs in its own task, so closing the page does not cut
it between its claim and its outcome. A
scheduled copy has 4 minutes, *Synchronise* 25 seconds; a pass stores at
least one batch, then stops if its budget is spent. A pass with work left
leaves the mailbox **pending** (still to finish) and stamps no copy time —
so the screen keeps watching instead of reading a partial pass as a
finished copy — and resumes at the next tick. After a refused password the
next attempt waits an hour (providers lock accounts that keep failing).

## Who sees what

Storage is apart from the blocks (migration `047_mailboxes.sql`): a
database is shared, a mailbox never is.

- Routes `/api/mailboxes*` and `/api/mails*` are private, hidden from
  restricted devices (`device_route` → 404) and user-only (share-link
  guests get 401).
- A mailbox and its mails are read by the person who connected it only;
  another person's mailbox or mail answers 404, like an unknown one.
- Removing a mailbox deletes it, its folders' marks and every copied
  mail (cascade). The real mailbox is not touched. Removing a household
  member removes their mailboxes the same way.
- The journal records `mailbox_added` / `mailbox_removed` (who, and which
  mailbox by its id — never the address, so one member's mailbox never
  surfaces to the owner through the journal; `docs/audit-log.md`).

## The password

- Sent in a request body only, never in an address (request lines reach
  the trace log). The mailbox address never goes in a query string
  either.
- Sealed with AES-256-GCM under a key derived (HKDF) from
  `DEVOTION_TOKEN_HMAC_KEY` with its own info string
  (`services/sealing.rs`, `SealPurpose::MailboxPassword`), the mailbox id
  as associated data. Without a configured HMAC key no mailbox can be
  added. Backups carry the HMAC key, so a restore opens the passwords
  again; under another key the copy fails and the mailbox must be added
  again.
- Never in a response, an error, the journal, a `Debug` output or a log
  line. async-imap traces every command it sends, LOGIN and its password
  included: the server's log subscriber silences `async_imap` and
  `imap_proto` below WARN whatever `RUST_LOG` says
  (`mail::quiet_imap_logs`). A test captures every log line at TRACE and
  searches it for the password.
- Errors are stored and returned as codes only (`auth_failed`,
  `unreachable`, `timeout`, `tls`, `private_address`, `protocol`,
  `too_many_mailboxes`, `invalid_address`, `other`), never the server's
  text.

## The address guard

`services/mail/net.rs`, the only way to reach a mail server:

- the host is resolved once and every address must be public (no
  loopback, private, link-local, CGNAT, unique-local…), unless
  `DEVOTION_MAILBOXES_ALLOW_PRIVATE=true`;
- the connection goes to one of those checked addresses (no second
  resolution, no DNS rebinding);
- reading: TLS from the first byte (implicit TLS, port 993 style),
  never STARTTLS or clear text; sending: direct TLS or a required
  STARTTLS (see *Sending*), never clear text; the host name is the SNI and the name the
  certificate must carry; roots are the Mozilla bundle.

## Settings

| Variable | Default | Effect |
|---|---|---|
| `DEVOTION_MAILBOXES_ALLOW_PRIVATE` | unset | `true`: mail servers on the local network or loopback are allowed |
| `DEVOTION_MAILBOXES_DEV_CA_FILE` | unset | a PEM authority trusted **only** for a loopback server and only with the previous setting (the development fake mailbox); read at start |
| `DEVOTION_MAILBOXES_REFRESH_MINUTES` | 5 | minutes between two copies of a mailbox (at least 2) |

Nothing turns the certificate check off. The development authority is
added to the trusted roots, and only when the address connected to is
a loopback one, so it can never vouch for a real mail server.

## Sending

`capture/send-mails` — the person writes, replies, replies to all or
forwards from their own mailbox. Plain text only.

**The composer.** A reply quotes the original under "Le …, … a écrit :"
with `>` lines and takes "RE:"; a forward takes "TR:", carries the
original's attachments (read from the mailbox when the mail leaves)
and starts with no recipient. Reply to all drops the person's own
addresses; a reply from Sent goes back to the original recipients.
Recipients get suggestions from the people of the person's own copied
mails only. Files added from the device: 25 MB in all.

**Drafts** live in Devotion only, never in the mailbox
(`mail_drafts`, `mail_draft_files`). The composer saves as the person
types and comes back on reopening.

**The send.** "Envoyer" queues the draft for 10 s; "Annuler" in that
window puts it back to a draft and nothing leaves. A worker
(`send::spawn_outbox`, a tick every 2 s) then claims due drafts one by
one (`FOR UPDATE SKIP LOCKED`) and sends:

```
draft ──Envoyer──▶ queued ──10 s──▶ sending ──▶ sent: Devotion's copy in Sent, draft gone
  ▲                  │                 ├──▶ failed  (readable reason, draft kept)
  └────Annuler───────┘                 └──▶ unknown (answer lost after the content left)
```

- **Never sent twice by itself.** When the connection breaks after the
  content went out, or a send stays `sending` over 5 minutes (a
  restart), the draft becomes `unknown`: the composer says the mail may
  have left and offers "Envoyer quand même"; Devotion never retries on
  its own.
- 100 sends per person per 24 h, counted when a mail is claimed; 100
  recipients per mail.
- The journal notes `mail_sent` (who, which mailbox), never the
  recipients nor the subject.

**SMTP** (`services/mail/smtp.rs`, written in house; `lettre` builds the
message only). Same address guard and certificate check as reading
(see *The address guard*), plus:

- direct TLS (port 465, Gmail) or STARTTLS (port 587, iCloud). Over
  STARTTLS the upgrade is required: a server that does not offer it, or
  sends bytes before the upgrade, is refused. Credentials only ever
  travel encrypted.
- AUTH PLAIN, or LOGIN when PLAIN is not offered. Replies are bounded
  (line length, line count) and every step has a timeout.
- Bcc is in the envelope, never in the headers. The `Message-ID` is
  Devotion's own; `In-Reply-To` and `References` keep the thread at the
  recipient's.

The server is guessed for Gmail (`smtp.gmail.com` 465), iCloud
(`smtp.mail.me.com` 587), Fastmail and OVH; otherwise Settings › Mails ›
Envoi takes host, port and security, tested before saving. The
reading password is used unless the person gives a sending one, sealed
apart (`SealPurpose::MailboxSmtpPassword`).

**Sent.** Devotion keeps its own copy in its Sent list right away
(`sent_by_devotion`, a local uid, never reset by a re-copy). When the
copy of the mailbox's Sent brings a mail with the same `Message-ID`,
Devotion's copy is dropped: one mail, not two. Gmail files the mail in
its Sent folder itself. **iCloud files nothing** (measured by the owner,
2 Oct. 2026), so for a mailbox marked `files_sent` (guessed for
`imap.mail.me.com`) Devotion files it (`services/mail/filing.rs`):

- the message as it left, Bcc kept (the sender's own record, as a phone
  files it), waits in `mail_sent_filings`;
- a filer (every 5 s) claims due filings and opens `imap::SentFiler`, a
  session apart from the read-only one that can only EXAMINE the Sent
  folder, search it and APPEND to it: no flag change, no delete, no
  move (owner's exception of 2 Oct. 2026);
- each attempt first searches for the `Message-ID`; only when absent is
  the message appended, marked `\Seen`, dated when sent. An answer lost
  after the append is found by the next search: never two copies;
- a failure (network, password, Sent not yet found) is tried again
  5 minutes later, for 7 days; then the filing is dropped and logged.
  The mail stays in Devotion's Sent whatever happens.

Mails sent before this existed are not filed afterwards: only their
text was kept.

**Who.** The owner of the mailbox from a trusted device; restricted
devices, guest links and the assistant get no sending route, another
person gets 404.

🔴 Not measured: that Gmail and iCloud keep Devotion's `Message-ID`
(otherwise Sent shows the mail twice), that iCloud accepts the append
and finds it by `HEADER Message-ID` at once, and that the production
server reaches ports 465 and 587.

## The fake mailbox (development)

```bash
cargo run -p devotion_back --example fake_mailbox -- --port 1993 --drip 60
```

It serves, over TLS on 127.0.0.1, an inbox and a sent folder with demo
mails (an invoice and a bank statement with PDF attachments, the larger
over 256 KB; a newsletter built like a real one — style sheet in the
body, padded preview text, spacer cells, remote images and a tracking
pixel; an Outlook reply with an embedded logo and a real PDF; a hostile
mail trying script, handlers, `javascript:` links, a form, a refresh, a
frame and an SVG script; an ISO-8859-1 mail; a mail too old for the
first copy), and with `--drip <seconds>` a new inbox mail at that
interval. The newsletter's images are served over HTTP on the next port
(`--images-port`), each request printed: it shows whether anything was
fetched before the person asked. Its authority is kept in `--dir`
(default: `<system temp>/devotion-fake-mailbox/`), so a restart of the
fake keeps it. It prints what to type and the two settings for the
backend:

```bash
DEVOTION_MAILBOXES_ALLOW_PRIVATE=true
DEVOTION_MAILBOXES_DEV_CA_FILE=<dir>/fake-mailbox-ca.pem
```

A fake sending server listens on `--smtp-port` (default 1587,
STARTTLS, password checked like the mailbox's). Each mail it receives
is printed and filed in the fake Sent folder with its `Message-ID`, as
Gmail does; `--smtp-keeps-sent false` files nothing, as iCloud does, and
lets the fake accept the APPEND Devotion then makes (each one printed)
once the mailbox is marked `files_sent` (the command is printed).

Then Settings › Mails: address `demo@devotion.test`, server `127.0.0.1`
(or `localhost`), port `1993`, user `demo@devotion.test`, password
`devotion-demo-password` (a value of this fake only).

The tests use the same server in memory (`services::mail::fake`,
feature `fake-imap`, enabled only by the crate's self dev-dependency;
`cargo tree -e normal` never shows `rcgen`).

`scripts/mail-e2e.sh` runs the whole path end to end: it starts the
fake and a throwaway backend (its own database `devotion_e2e_mail` on
:5436, port 3343, its own HMAC key), then guesses, tests, adds, copies,
lists page by page, opens and removes a mailbox through the real
routes, checks the layouts (no image address, no remote request before
asking, the logo, the PDF, the hostile mail), that another person gets
404 and that the password is in no response, no log line and no clear
database column. It also sends one mail from the mailbox playing iCloud
(the fake files nothing in Sent) and checks that the running server
files it there once, read, and that Sent then lists it once. It stops
everything and drops its database on exit; it never touches the dev
server or the dev database.

## Limits

10 mailboxes per person; pages of 100 mails at most (50 by default).
Sending: plain text only, 25 MB of attachments, 100 mails a day.
Mails are searched in the Mails screen only: not in the global search,
the semantic index, the export or the offline cache, and the assistant
does not read them yet. CSS background images are not shown. Remote
images are fetched again at each viewing (no cache).

🔴 Not measured: the layouts of the owner's real mails, and the desktop
application (the frame, opening a PDF) — checked in a browser only.
