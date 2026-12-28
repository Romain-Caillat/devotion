# Reading a mail

**State** : settled · 2026-10-02

**Resolves** : [Opening a mail is safe](../../rules/mail/opening-a-mail-is-safe.md), [A mailbox has one reader](../../rules/mail/a-mailbox-has-one-reader.md)

**Solution** : The layout is cleaned when copied, then shown in a frame that runs no script.

**Diagram** :

```text
HTML -> ammonia -> sandboxed frame
```

**How** : 

- **Mails live apart and are never shared.** Dedicated tables, not blocks (`047_mailboxes.sql`): a database is shared, a mailbox never is. Every read takes the owner's id; another person's mailbox or mail answers 404. Routes are private, hidden from restricted devices and share-link guests. The journal records who and which mailbox (by id), never the address — another member's address must not reach the owner-read journal.
- **A layout runs nothing, fetches nothing on its own.** (Replaces "plain text only", 2 Oct 2026, capture/read-mails-as-sent.) Three walls: ammonia at copy time (`html.rs`: no script/handler/form/frame/meta/ base/link, CSS that can fetch nothing, **no image address left in the HTML**: `cid:` only); the frame sandboxed **without `allow-scripts`** (`allow-same-origin` only to measure and place images — never add `allow-scripts` next to it); the frame's own policy (`img-src blob:` only). Remote images: the server fetches the `n`-th address of the owner's own mail, never one the client sends (else an open proxy). An attachment opens in place only as PDF or raster image: a `blob:` page runs under the app's origin.
- **Read state is the person's.** `seen` (Devotion) apart from `server_seen` (the mailbox flag last read): a copy turns a mail read only on an unread→read change of the flag, never unread. Never STORE. New copy-time columns go in `store_batch`'s DO UPDATE list; per-person state never does.
- **The text is computed once, at copy time; the message is not kept.** A change to the reduction (`content.rs`) reaches copied mails only by a new copy: a migration sets every `mailbox_folders.last_uid` to 0 (050 did) and `store_batch` rewrites each mail in place (ON CONFLICT DO UPDATE, same id). Never make that insert DO NOTHING again.

*mail-parser's `html_to_text` only knows bare tags*

It skips `<head>`, `<style>`, `<script>` and breaks at `<br>` only when the tag has **no attribute**: `<style type="text/css">` in a newsletter's body put its CSS at the top of the text and the snippet. It also drops a plain space typed after a tag at the start of a line. `content.rs` removes those elements and normalises `<br>` before the reduction, spaces cells with `&#32;`, then tidies lines (invisible padding, blank runs). Mails written by hand in tests are not enough: put the trap in `content.rs`'s tests and in the fake newsletter.

**Tickets** : [`trials/try-the-mailbox`](../../tickets/trials/try-the-mailbox.md), [`capture/turn-mail-into-entry`](../../tickets/capture/turn-mail-into-entry.md)
