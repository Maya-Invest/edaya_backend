-- Mirror preview::capacity for one class. Count each student once, including
-- transfers into this class and excluding skipped or unchanged placements.
SELECT json_array(doc->>'$.capacity', (
    SELECT count(*) FROM (
        SELECT student FROM enrollments
        WHERE class=?3 AND status='active' AND doc->>'$.academicYearId'=?2
        UNION
        SELECT doc->>'$.targetId' FROM import_rows
        WHERE batch=?1 AND doc->>'$.proposed.classGroupId'=?3
        AND doc->>'$.outcome'='pending' AND doc->>'$.type'='students'
        AND (doc->>'$.current' IS NULL OR (doc->>'$.effectiveMode'<>'S'
             AND doc->>'$.current.classGroupId' IS NOT doc->>'$.proposed.classGroupId'))
    )
)) AS doc FROM classes WHERE id=?3 AND year=?2 AND doc->>'$.capacity' IS NOT NULL
