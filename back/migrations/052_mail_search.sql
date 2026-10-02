-- capture/search-mails — find a mail by any word of its subject, its
-- people or its text, whatever the case and the accents ("electricite"
-- finds "Électricité").
--
-- `devotion_fold` lowercases and strips accents; the query goes through
-- the same function, so both sides always agree. `unaccent` is called
-- with its dictionary named, which makes the wrapper safely IMMUTABLE
-- (needed for a generated column). The trigram index serves
-- `LIKE '%word%'` (pg_trgm, 004).
--
-- Computed from columns the copy already fills: no new copy needed.
CREATE EXTENSION IF NOT EXISTS unaccent;

CREATE OR REPLACE FUNCTION devotion_fold(t text) RETURNS text
  LANGUAGE sql IMMUTABLE PARALLEL SAFE STRICT
  AS $$ SELECT lower(public.unaccent('public.unaccent'::regdictionary, t)) $$;

ALTER TABLE mails ADD COLUMN search_text TEXT GENERATED ALWAYS AS (
  devotion_fold(
    coalesce(subject, '') || ' ' || coalesce(from_name, '') || ' ' ||
    coalesce(from_address, '') || ' ' ||
    jsonb_path_query_array(to_addrs, '$[*].*')::text || ' ' ||
    jsonb_path_query_array(cc_addrs, '$[*].*')::text || ' ' ||
    body_text
  )
) STORED;

CREATE INDEX idx_mails_search ON mails USING gin (search_text gin_trgm_ops);
