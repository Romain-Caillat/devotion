-- Emit a NOTIFY on block_changes whenever a block is inserted, updated, or deleted.
-- Used by the Axum server to broadcast events to GraphQL subscriptions.

CREATE OR REPLACE FUNCTION notify_block_change()
RETURNS TRIGGER AS $$
DECLARE
  payload JSONB;
BEGIN
  IF TG_OP = 'DELETE' THEN
    payload = jsonb_build_object(
      'id', OLD.id,
      'eventType', 'DELETE',
      'blockType', OLD.type
    );
  ELSE
    payload = jsonb_build_object(
      'id', NEW.id,
      'eventType', TG_OP,
      'blockType', NEW.type
    );
  END IF;
  PERFORM pg_notify('block_changes', payload::text);
  RETURN COALESCE(NEW, OLD);
END;
$$ LANGUAGE plpgsql;

CREATE TRIGGER blocks_notify_change
  AFTER INSERT OR UPDATE OR DELETE ON blocks
  FOR EACH ROW EXECUTE FUNCTION notify_block_change();
