-- Preserve FIFO across newly requested jobs and expired leases. Compare
-- instants, since two offsets can represent the same deadline.
WITH candidates AS (
    SELECT min(rowid) AS first_id FROM documents WHERE state='requested'
    UNION ALL
    SELECT min(rowid) FROM documents
    WHERE state='rendering' AND julianday(lease)<=julianday(?1)
)
SELECT doc FROM documents WHERE rowid=(SELECT min(first_id) FROM candidates)
