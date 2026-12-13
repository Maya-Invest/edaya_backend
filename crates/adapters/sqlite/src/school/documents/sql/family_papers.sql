-- The write transaction adds/removes this entry according to Projection::paper.
-- Restrict the page before reading any large render packets.
SELECT d.doc->'$.projection' AS doc
FROM family_papers p CROSS JOIN documents d ON d.id=p.id
WHERE p.student=?1 AND p.year=?2 AND p.id>?3
  AND d.state='ready' AND d.doc->>'$.projection.studentId'=?1
  AND d.doc->>'$.projection.academicYearId'=?2
ORDER BY p.id LIMIT ?4
