-- access/enforce-encryption-tiers — tie a learned example to the capture
-- it was made from.
--
-- Protecting a file erases what was read from it: its capture, and the
-- example confirmed from that capture. Examples were matched to their
-- capture by summary text only, so protecting one monthly bill also
-- erased the example of another bill read with the same summary.
-- `capture_id` names the capture; rows written before this migration
-- have none and keep the summary match (erasing too much there is the
-- safe side: an example holds what was read from the document).
--
-- No foreign key: deleting a capture otherwise (its upload purged) must
-- not take the person's corrections with it, as before.
ALTER TABLE document_examples ADD COLUMN IF NOT EXISTS capture_id UUID;

CREATE INDEX IF NOT EXISTS document_examples_capture_idx
    ON document_examples (capture_id) WHERE capture_id IS NOT NULL;
