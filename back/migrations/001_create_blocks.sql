CREATE TABLE blocks (
    id              UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    type            TEXT NOT NULL,
    parent_id       UUID REFERENCES blocks(id) ON DELETE SET NULL,
    sort_order      FLOAT8 NOT NULL DEFAULT 0,
    version         BIGINT NOT NULL DEFAULT 1,
    properties      JSONB NOT NULL DEFAULT '{}',
    encryption_tier SMALLINT NOT NULL DEFAULT 4,
    alive           BOOLEAN NOT NULL DEFAULT true,
    created_by      UUID,
    updated_by      UUID,
    created_at      TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at      TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX idx_blocks_parent_id ON blocks(parent_id);
CREATE INDEX idx_blocks_type ON blocks(type);
CREATE INDEX idx_blocks_alive ON blocks(alive) WHERE alive = true;

CREATE OR REPLACE FUNCTION set_updated_at()
RETURNS TRIGGER AS $$
BEGIN
    NEW.updated_at = now();
    RETURN NEW;
END;
$$ LANGUAGE plpgsql;

CREATE TRIGGER blocks_set_updated_at
    BEFORE UPDATE ON blocks
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
