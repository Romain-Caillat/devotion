-- intelligence/configure-models — the language model providers the
-- owner configures, and each person's choice of model per use.
--
-- `api_key_sealed` is the provider's API key sealed with AES-256-GCM
-- under a key derived from `DEVOTION_TOKEN_HMAC_KEY`
-- (`services::llm::secret`): `v1.<nonce b64>.<ciphertext b64>`, the
-- provider id as associated data. It is never returned; `api_key_last4`
-- is what the screen shows ("•••• ends with 4f2a").
--
-- `models` is `[{id, label, capabilities: ["text"|"vision"], egress?}]`;
-- `egress` is present only when the owner overrode the label derived
-- from `base_url` (see `services::llm::egress`).
CREATE TABLE llm_providers (
    id             UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    name           TEXT NOT NULL,
    kind           TEXT NOT NULL,
    base_url       TEXT NOT NULL,
    api_key_sealed TEXT,
    api_key_last4  TEXT,
    models         JSONB NOT NULL DEFAULT '[]'::jsonb,
    created_at     TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at     TIMESTAMPTZ NOT NULL DEFAULT now()
);

-- One row per person and use (`questions`, `documents`). No row = no
-- model: nothing is active until someone chooses. Deleting a provider
-- deletes the choices that pointed at it; a model removed from a
-- provider's list resolves as "no model" (checked when resolving).
CREATE TABLE llm_model_choices (
    user_id     UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    purpose     TEXT NOT NULL,
    provider_id UUID NOT NULL REFERENCES llm_providers(id) ON DELETE CASCADE,
    model_id    TEXT NOT NULL,
    updated_at  TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (user_id, purpose)
);
