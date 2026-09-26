-- access/type-approval-number — the approving device types the number
-- the new device shows, instead of comparing it.
--
-- Wrong numbers are counted on the request itself (not per session),
-- so every trusted device of the account shares one budget; the last
-- miss closes the request (status 'wrong_number'). Numbers are now four
-- digits (1000-9999), which still fits the SMALLINT column.

ALTER TABLE device_requests
  ADD COLUMN number_misses SMALLINT NOT NULL DEFAULT 0;
