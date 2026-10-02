-- capture/sync-mailboxes — copy every mailbox again, once.
--
-- A mail's text and snippet are computed at copy time and the message
-- itself is not kept. The HTML reduction used to leak a newsletter's
-- CSS (`<style type="text/css">` in the body), keep the invisible padding
-- of its preview text and leave long runs of blank lines. Setting each
-- folder's mark back to 0 makes the next copy read the folder's window
-- again (`copy_since` is unchanged); `store_batch` replaces each mail in
-- place, so ids, and links to them, survive. Nothing is written to the
-- real mailbox.
UPDATE mailbox_folders SET last_uid = 0;
UPDATE mailboxes SET next_sync_at = now();
