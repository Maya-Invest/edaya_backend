-- Preserve frozen assets while an outstanding render or retry can still use them.
SELECT json_array(c.key,c.after) AS doc FROM object_cleanup c
WHERE (c.retired IS NOT NULL OR NOT EXISTS(
    SELECT 1 FROM attachments WHERE storage_key=c.key
)) AND (c.retired IS NULL OR NOT EXISTS(
    SELECT 1 FROM documents d, json_each(d.doc,'$.assets') a
    WHERE d.state IN ('requested','rendering','failed') AND a.value->>'$.storageKey'=c.key
))
ORDER BY c.after,c.key LIMIT 1
