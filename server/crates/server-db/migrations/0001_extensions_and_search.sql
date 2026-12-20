-- Extensions and full-text search configurations (spec §5.3).
--
-- Each message's language is detected by the indexer (ru, es, en, anything else) and its
-- `tsv` is built with the matching configuration. All four fold accents through `unaccent`
-- (which also maps Cyrillic `ё` to `е`), so `cedula` finds `cédula` and `счет` finds `счёт`.

CREATE EXTENSION IF NOT EXISTS vector;
CREATE EXTENSION IF NOT EXISTS pg_trgm;
CREATE EXTENSION IF NOT EXISTS unaccent;

CREATE TEXT SEARCH CONFIGURATION hd_russian (COPY = russian);
ALTER TEXT SEARCH CONFIGURATION hd_russian
    ALTER MAPPING FOR hword, hword_part, word WITH unaccent, russian_stem;

CREATE TEXT SEARCH CONFIGURATION hd_spanish (COPY = spanish);
ALTER TEXT SEARCH CONFIGURATION hd_spanish
    ALTER MAPPING FOR hword, hword_part, word, asciihword, asciiword, hword_asciipart
    WITH unaccent, spanish_stem;

CREATE TEXT SEARCH CONFIGURATION hd_english (COPY = english);
ALTER TEXT SEARCH CONFIGURATION hd_english
    ALTER MAPPING FOR hword, hword_part, word WITH unaccent, english_stem;

CREATE TEXT SEARCH CONFIGURATION hd_simple (COPY = simple);
ALTER TEXT SEARCH CONFIGURATION hd_simple
    ALTER MAPPING FOR hword, hword_part, word, asciihword, asciiword, hword_asciipart
    WITH unaccent, simple;

-- The configuration for a language code; anything unknown is `hd_simple`.
CREATE FUNCTION hd_ts_config(lang text) RETURNS regconfig
LANGUAGE sql IMMUTABLE PARALLEL SAFE AS $$
    SELECT CASE lang
        WHEN 'ru' THEN 'hd_russian'::regconfig
        WHEN 'es' THEN 'hd_spanish'::regconfig
        WHEN 'en' THEN 'hd_english'::regconfig
        ELSE 'hd_simple'::regconfig
    END
$$;

-- A message's document: its text weighted A, the text of its media and links weighted B.
CREATE FUNCTION hd_message_tsv(lang text, body text, aux text) RETURNS tsvector
LANGUAGE sql STABLE PARALLEL SAFE AS $$
    SELECT setweight(to_tsvector(hd_ts_config(lang), coalesce(body, '')), 'A')
        || setweight(to_tsvector(hd_ts_config(lang), coalesce(aux, '')), 'B')
$$;

-- A query in every configuration at once, since a message is indexed in its own language
-- and the person may search in any of the three.
CREATE FUNCTION hd_query(q text) RETURNS tsquery
LANGUAGE sql STABLE PARALLEL SAFE AS $$
    SELECT websearch_to_tsquery('hd_russian', q)
        || websearch_to_tsquery('hd_spanish', q)
        || websearch_to_tsquery('hd_english', q)
        || websearch_to_tsquery('hd_simple', q)
$$;
