-- Publication, personal reads and dispatch share these audience rules.
-- ?1 is the selected year and ?2 is the time at which access is checked.
WITH accounts(kind,actor,subject) AS (
    SELECT 'staff', id, doc->>'$.subjectId' FROM staff_members WHERE doc->>'$.isActive'
    UNION ALL
    SELECT 'teacher', id, doc->>'$.subjectId' FROM teachers WHERE doc->>'$.isActive'
    UNION ALL
    SELECT 'guardian', id, doc->>'$.subjectId' FROM guardians WHERE coalesce(doc->>'$.hasAccess', 1)
    UNION ALL
    SELECT 'student', id, doc->>'$.subjectId' FROM students WHERE doc->>'$.status' = 'active'
)
