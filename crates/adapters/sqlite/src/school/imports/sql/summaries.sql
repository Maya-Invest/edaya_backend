-- Omit cell data and drafts. Access checks still see every target and link.
SELECT json_object('type', doc->>'$.type', 'targetId', doc->>'$.targetId',
                   'resolvedReferences', doc->'$.resolvedReferences',
                   'outcome', doc->>'$.outcome', 'result', doc->'$.result') AS doc
FROM import_rows WHERE batch=? ORDER BY id
