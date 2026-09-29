-- intelligence/answer-questions — tag the obvious columns of existing
-- databases once, so a question to Devotion finds them through the
-- semantic index (a date is a date, an amount in euros is an amount).
--
-- ONE-TIME by construction: a migration runs once, so a tag someone
-- removes afterwards stays removed. New columns get the same rule when
-- they are created (`semantic_index_service::auto_tags`, the reference
-- copy of this rule; keep both in step if it is ever re-run).
--
-- The rule, conservative on purpose, for a column with NO tag at all
-- that is not protected (`protection`) nor decorated encrypted:
--   date   → is-deadline when named like one (échéance, limite,
--            expiration, péremption, deadline, "due"), else is-event
--   number → is-amount when named like money (montant, prix, coût,
--            total, somme, tarif, salaire, loyer, solde, budget,
--            paiement, dépense, recette, frais, euro, amount, price,
--            cost, "ht", "ttc", "eur", or a € sign)
--   text   → is-location when named like a place (lieu, adresse,
--            ville, endroit, emplacement, localisation, address,
--            location, city, "place")
-- A stem matches at the start of a word; quoted words match whole.
--
-- Writing a collection's schema fires the index trigger, which
-- recomputes that collection's rows (migration 016): nothing else to do.

CREATE OR REPLACE FUNCTION pg_temp.auto_tag(ptype TEXT, pname TEXT) RETURNS TEXT AS $$
DECLARE
    n TEXT := translate(lower(coalesce(pname, '')), 'àâäéèêëîïôöùûüçÀÂÄÉÈÊËÎÏÔÖÙÛÜÇ', 'aaaeeeeiioouuucaaaeeeeiioouuuc');
    w TEXT := '(^|[^a-z0-9])';
    e TEXT := '($|[^a-z0-9])';
BEGIN
    IF ptype = 'date' THEN
        IF n ~ (w || '(echeance|deadline|limite|expir|peremption)')
           OR n ~ (w || 'due' || e) THEN
            RETURN 'is-deadline';
        END IF;
        RETURN 'is-event';
    ELSIF ptype = 'number' THEN
        IF position('€' in n) > 0
           OR n ~ (w || '(montant|prix|cout|total|somme|amount|price|cost|tarif|salaire|loyer|solde|budget|paiement|depense|recette|frais|euro)')
           OR n ~ (w || '(ht|ttc|eur)' || e) THEN
            RETURN 'is-amount';
        END IF;
    ELSIF ptype = 'text' THEN
        IF n ~ (w || '(lieu|adresse|address|location|localisation|ville|city|endroit|emplacement)')
           OR n ~ (w || 'place' || e) THEN
            RETURN 'is-location';
        END IF;
    END IF;
    RETURN NULL;
END;
$$ LANGUAGE plpgsql IMMUTABLE;

CREATE OR REPLACE FUNCTION pg_temp.auto_tag_of(prop JSONB) RETURNS TEXT AS $$
    SELECT CASE
        WHEN jsonb_typeof(prop) <> 'object' THEN NULL
        WHEN jsonb_typeof(prop->'semanticTags') = 'array'
             AND jsonb_array_length(prop->'semanticTags') > 0 THEN NULL
        WHEN prop ? 'protection' AND jsonb_typeof(prop->'protection') <> 'null' THEN NULL
        WHEN COALESCE(prop->'decorators', '[]'::jsonb)
             ?| ARRAY['zero-knowledge', 'encrypted-server', 'encrypted-rest'] THEN NULL
        ELSE pg_temp.auto_tag(prop->>'type', prop->>'name')
    END;
$$ LANGUAGE sql IMMUTABLE;

UPDATE blocks c
   SET properties = jsonb_set(
         c.properties,
         '{schema}',
         (SELECT jsonb_agg(
                   CASE WHEN pg_temp.auto_tag_of(s.prop) IS NULL THEN s.prop
                        ELSE s.prop || jsonb_build_object(
                                 'semanticTags', jsonb_build_array(pg_temp.auto_tag_of(s.prop)))
                   END
                   ORDER BY s.ord)
            FROM jsonb_array_elements(c.properties->'schema') WITH ORDINALITY AS s(prop, ord)))
 WHERE c.type = 'collection'
   AND jsonb_typeof(c.properties->'schema') = 'array'
   AND EXISTS (
         SELECT 1 FROM jsonb_array_elements(c.properties->'schema') AS p(prop)
          WHERE pg_temp.auto_tag_of(p.prop) IS NOT NULL);
