-- Limit each branch to the selected profiles before joining class records.
, enrolled AS NOT MATERIALIZED (
    SELECT e.class, e.student
    FROM enrollments e JOIN students s ON s.id = e.student
    WHERE e.status = 'active' AND s.doc->>'$.status' = 'active' AND e.doc->>'$.academicYearId' = ?1
), roster(kind,actor,class) AS NOT MATERIALIZED (
    SELECT 'student', student, class FROM enrolled
    WHERE student IN (SELECT actor FROM profiles WHERE kind = 'student')
    UNION ALL
    SELECT 'guardian', g.guardian, e.class
    FROM guardian_links g JOIN enrolled e ON e.student = g.student
    WHERE g.guardian IN (SELECT actor FROM profiles WHERE kind = 'guardian')
    UNION ALL
    SELECT 'teacher', t.teacher, coalesce(t.class, o.class)
    FROM teacher_assignments t LEFT JOIN class_subjects o ON o.id = t.offering
    WHERE t.teacher IN (SELECT actor FROM profiles WHERE kind = 'teacher')
      AND t.year = ?1 AND t.doc->>'$.status' = 'active'
      AND (t.doc->>'$.startsAt' IS NULL OR julianday(t.doc->>'$.startsAt') <= julianday(?2))
      AND (t.doc->>'$.endsAt' IS NULL OR julianday(t.doc->>'$.endsAt') > julianday(?2))
), membership AS MATERIALIZED (
    SELECT r.kind, r.actor, r.class, c.doc->>'$.gradeLevelId' AS grade
    FROM roster r JOIN classes c ON c.id = r.class
)
