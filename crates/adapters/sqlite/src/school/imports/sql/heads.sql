-- One indexed seek per kind. The domain catalog owns the ordering across kinds.
SELECT r.doc FROM (
    SELECT DISTINCT doc->>'$.type' AS kind FROM import_files WHERE batch=?1
) f CROSS JOIN import_rows r
WHERE r.id=(
    SELECT id FROM import_rows
    WHERE batch=?1 AND doc->>'$.outcome'='pending' AND doc->>'$.type'=f.kind
    ORDER BY id LIMIT 1
)
