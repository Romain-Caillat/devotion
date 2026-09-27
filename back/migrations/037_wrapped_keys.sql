-- access/enforce-encryption-tiers — key management and the server data
-- model of protected values. See `docs/security-model.md`, "Technical
-- appendix: protected values", for the whole design.
--
-- The server NEVER holds a level key in clear. What it stores:
--
-- 1. `wrapped_keys` — copies of a user's level keys (`K_secret`,
--    `K_yubikey`), each encrypted (AES-256-GCM) on the client under a key
--    derived from a passkey's WebAuthn PRF output (`wrapper = 'passkey'`)
--    or from the paper recovery card (`wrapper = 'recovery'`, Argon2id
--    parameters in `kdf`). Ciphertext only.
--    - `key_version` counts rotations of one level key; `key_id` is a
--      public fingerprint of the key (HKDF of it), identical on every copy
--      of the same key, so the server can refuse a copy that would wrap a
--      different key under an existing version.
--    - `salt` is the PRF input (passkey) or the KDF salt (card), public by
--      design: it is what lets the client ask the authenticator for the
--      same secret again.
--    - The paper card never wraps `K_yubikey` (decided model: YubiKey
--      fields open only with a YubiKey), enforced here too.
--    - Deleting a passkey deletes its copies (FK cascade); removing a
--      member deletes the account row, hence every copy.
CREATE TABLE wrapped_keys (
  id            UUID PRIMARY KEY DEFAULT gen_random_uuid(),
  user_id       UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  level         TEXT NOT NULL CHECK (level IN ('secret', 'yubikey')),
  key_version   INTEGER NOT NULL CHECK (key_version >= 1),
  key_id        TEXT NOT NULL,
  wrapper       TEXT NOT NULL CHECK (wrapper IN ('passkey', 'recovery')),
  passkey_id    UUID REFERENCES passkeys(id) ON DELETE CASCADE,
  -- What the client says the passkey is ('platform' | 'security-key').
  -- A claim, not a proof: it only keeps an honest client from wrapping
  -- K_yubikey under a phone passkey.
  authenticator TEXT CHECK (authenticator IN ('platform', 'security-key')),
  alg           TEXT NOT NULL,
  salt          TEXT NOT NULL,
  kdf           JSONB,
  iv            TEXT NOT NULL,
  ct            TEXT NOT NULL,
  created_at    TIMESTAMPTZ NOT NULL DEFAULT now(),
  CHECK ((wrapper = 'passkey') = (passkey_id IS NOT NULL)),
  CHECK ((wrapper = 'passkey') = (authenticator IS NOT NULL)),
  CHECK ((wrapper = 'recovery') = (kdf IS NOT NULL)),
  CHECK (wrapper = 'passkey' OR level = 'secret'),
  CHECK (level = 'secret' OR authenticator = 'security-key')
);

CREATE INDEX wrapped_keys_user_idx ON wrapped_keys (user_id, level, key_version);
CREATE UNIQUE INDEX wrapped_keys_one_per_passkey
  ON wrapped_keys (user_id, level, key_version, passkey_id)
  WHERE passkey_id IS NOT NULL;

-- 2. An uploaded file encrypted on the client: the bytes on disk are the
--    ciphertext, this column is the rest of its envelope
--    `{v, level, alg, iv, kv, preview?}`. NULL = an ordinary file.
ALTER TABLE files ADD COLUMN encryption JSONB;

-- 3. A protected property value is an envelope object
--    `{v, level, alg, kv, iv, ct, preview?}` in `properties.values`.
--    The semantic index sees its clear `preview` only, read as the
--    column's type (a date preview still drives deadlines). Same
--    function signature: the triggers and the lock order of migration
--    016 are untouched.
CREATE OR REPLACE FUNCTION semantic_index_cell_values(ptype TEXT, v JSONB)
RETURNS TABLE (value_text TEXT, value_number NUMERIC, value_date TIMESTAMPTZ) AS $$
DECLARE
    d TIMESTAMPTZ;
BEGIN
    IF v IS NOT NULL AND jsonb_typeof(v) = 'object' AND v ? 'ct' THEN
        v := v -> 'preview';
        IF v IS NOT NULL AND jsonb_typeof(v) = 'string' AND ptype = 'number' THEN
            BEGIN
                v := to_jsonb((v #>> '{}')::NUMERIC);
            EXCEPTION WHEN others THEN
                RETURN;
            END;
        END IF;
    END IF;
    IF v IS NULL OR jsonb_typeof(v) = 'null' THEN
        RETURN;
    END IF;
    IF ptype = 'number' THEN
        IF jsonb_typeof(v) = 'number' THEN
            RETURN QUERY SELECT NULL::TEXT, v::NUMERIC, NULL::TIMESTAMPTZ;
        END IF;
    ELSIF ptype = 'date' THEN
        IF jsonb_typeof(v) = 'string' THEN
            d := semantic_index_parse_date(v #>> '{}');
            IF d IS NOT NULL THEN
                RETURN QUERY SELECT NULL::TEXT, NULL::NUMERIC, d;
            END IF;
        END IF;
    ELSIF ptype = 'boolean' THEN
        IF jsonb_typeof(v) = 'boolean' THEN
            RETURN QUERY SELECT v #>> '{}', NULL::NUMERIC, NULL::TIMESTAMPTZ;
        END IF;
    ELSIF ptype = 'multi-select' THEN
        IF jsonb_typeof(v) = 'array' THEN
            RETURN QUERY
                SELECT x #>> '{}', NULL::NUMERIC, NULL::TIMESTAMPTZ
                  FROM jsonb_array_elements(v) AS x
                 WHERE jsonb_typeof(x) = 'string' AND x #>> '{}' <> '';
        END IF;
    ELSIF ptype IN ('text', 'select') THEN
        IF jsonb_typeof(v) = 'string' AND v #>> '{}' <> '' THEN
            RETURN QUERY SELECT v #>> '{}', NULL::NUMERIC, NULL::TIMESTAMPTZ;
        END IF;
    END IF;
END;
$$ LANGUAGE plpgsql STABLE;
