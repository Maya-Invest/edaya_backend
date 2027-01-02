-- Run on an authorized read-only copy of one School database before rollout.
-- Record only the total. Any mismatch needs a separate repair decision.
SELECT COUNT(*) AS mismatched_enrollments
FROM enrollments AS e
JOIN classes AS c ON c.id = e.class
WHERE (e.doc ->> '$.academicYearId') IS NOT c.year;
