-- intelligence/cap-model-spending — what the household's models cost,
-- and the monthly cap the owner sets.
--
-- Prices live with each model in `llm_providers.models`
-- (`price: {input, output}`, euros per million tokens, as the provider
-- shows them). A remote model without a price cannot be chosen or used;
-- a model that stays home is free.
--
-- One row of settings for the whole household. The cap starts at 10 €
-- so a fresh install is never uncapped.
CREATE TABLE llm_spending_settings (
    singleton          BOOLEAN PRIMARY KEY DEFAULT TRUE CHECK (singleton),
    monthly_cap_micros BIGINT NOT NULL CHECK (monthly_cap_micros >= 0),
    updated_at         TIMESTAMPTZ NOT NULL DEFAULT now()
);
INSERT INTO llm_spending_settings (singleton, monthly_cap_micros) VALUES (TRUE, 10000000);

-- One row per model call to a paid model: what the provider reported
-- it consumed, and what that costs at the price entered then, in
-- micro-euros. `reported = false`: the provider said nothing, the call
-- counts 0 (shown to the owner). No content, ever.
--
-- `user_id` is kept NULL when a member is removed: the household's
-- month total must not drop. No FK on `provider_id`: removing a
-- provider must not erase what it cost this month.
CREATE TABLE llm_usage (
    id            UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    user_id       UUID REFERENCES users(id) ON DELETE SET NULL,
    purpose       TEXT NOT NULL,
    provider_id   UUID NOT NULL,
    model_id      TEXT NOT NULL,
    input_tokens  BIGINT NOT NULL DEFAULT 0,
    output_tokens BIGINT NOT NULL DEFAULT 0,
    reported      BOOLEAN NOT NULL,
    cost_micros   BIGINT NOT NULL CHECK (cost_micros >= 0),
    created_at    TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX llm_usage_created_at ON llm_usage (created_at);
CREATE INDEX llm_usage_user_created_at ON llm_usage (user_id, created_at);

-- "Cap reached" is journaled once per month and cap value: raising the
-- cap and reaching it again journals again.
CREATE TABLE llm_cap_reached (
    month      DATE NOT NULL,
    cap_micros BIGINT NOT NULL,
    PRIMARY KEY (month, cap_micros)
);
