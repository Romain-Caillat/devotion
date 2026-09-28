-- platform/translate-the-interface — a block the person never titled
-- stores an empty title, and each reader's interface shows its own
-- "Untitled" in the reader's language. Until now the server wrote the
-- English default into the data ("Untitled", "Untitled dashboard",
-- "Untitled view", "Untitled (Copy)"), which French readers saw as is.
--
-- Clears exactly those stored defaults. The edit date is left alone:
-- nobody edited these pages.

ALTER TABLE blocks DISABLE TRIGGER blocks_set_updated_at;

UPDATE blocks
SET properties = jsonb_set(properties, '{title}', '""'::jsonb)
WHERE type IN ('page', 'dashboard', 'global-view')
  AND properties->>'title' IN ('Untitled', 'Untitled dashboard', 'Untitled view', 'Untitled (Copy)');

ALTER TABLE blocks ENABLE TRIGGER blocks_set_updated_at;
