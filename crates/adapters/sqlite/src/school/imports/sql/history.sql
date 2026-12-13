-- Seek within the cursor timestamp first, then back through older batches.
-- Separate ranges let SQLite use both columns of import_chronology even
-- when many imports were created at the same instant.
WITH cursor AS (
    SELECT doc->>'$.createdAt' AS stamp FROM import_batches WHERE id=?1
)
SELECT doc FROM (
    SELECT doc, doc->>'$.createdAt' AS stamp, id FROM import_batches
    WHERE doc->>'$.createdAt'=(SELECT stamp FROM cursor) AND id<?1
    UNION ALL
    SELECT doc, doc->>'$.createdAt' AS stamp, id FROM import_batches
    WHERE doc->>'$.createdAt'<(SELECT stamp FROM cursor)
    ORDER BY stamp DESC, id DESC LIMIT ?2
)
