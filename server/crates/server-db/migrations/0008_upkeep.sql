-- The auxiliary text of messages (the text of their media and of the pages they link to) and
-- the tsv built from it, in one place: the indexer rebuilds it as media and pages arrive, and
-- the retention job rebuilds it for the messages whose transcripts it removed, so a removed
-- transcript is no longer searchable. Returns how many messages changed.
CREATE FUNCTION hd_rebuild_aux(chat_ids bigint[], msg_ids bigint[]) RETURNS bigint
LANGUAGE plpgsql AS $$
DECLARE
    changed bigint;
BEGIN
    WITH aux AS (
        SELECT mx.chat_id, mx.msg_id,
          NULLIF(left(concat_ws(E'\n',
            (SELECT string_agg(concat_ws(E'\n', left(mm.text, 200000), left(mm.description, 20000)), E'\n')
               FROM message_media mm WHERE mm.chat_id = mx.chat_id AND mm.msg_id = mx.msg_id),
            (SELECT string_agg(concat_ws(E'\n', l.title, left(l.text, 2000)), E'\n')
               FROM message_links ml
               JOIN links l ON l.url_hash = ml.url_hash AND l.status = 'ok'
              WHERE ml.chat_id = mx.chat_id AND ml.msg_id = mx.msg_id)
          ), 300000), '') AS aux_text
        FROM UNNEST(chat_ids, msg_ids) AS k(chat_id, msg_id)
        JOIN messages mx ON mx.chat_id = k.chat_id AND mx.msg_id = k.msg_id
    )
    UPDATE messages m
       SET aux_text = a.aux_text, tsv = hd_message_tsv(m.lang, m.text, a.aux_text),
           updated_at = now()
      FROM aux a
     WHERE m.chat_id = a.chat_id AND m.msg_id = a.msg_id
       AND m.aux_text IS DISTINCT FROM a.aux_text;
    GET DIAGNOSTICS changed = ROW_COUNT;
    RETURN changed;
END
$$;
