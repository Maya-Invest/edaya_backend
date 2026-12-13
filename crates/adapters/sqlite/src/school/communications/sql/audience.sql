-- Use separate indexed lookups for broadcast, direct, class and grade targets.
, audience AS (
    SELECT a.kind, a.actor, a.subject, t.id, t.announcement, t.doc, n.doc->>'$.schoolId' AS school
    FROM profiles a
    JOIN announcement_targets t ON (
        t.kind = 'school'
        OR t.kind = CASE a.kind
            WHEN 'staff' THEN 'all_staff'
            WHEN 'student' THEN 'all_students'
            WHEN 'guardian' THEN 'all_guardians'
        END
        OR (t.destination = a.actor AND t.kind = CASE a.kind
            WHEN 'staff' THEN 'staff_member'
            WHEN 'student' THEN 'student'
            WHEN 'guardian' THEN 'guardian'
        END)
        OR (t.kind = 'class_group' AND t.destination IN (
            SELECT class FROM membership WHERE kind = a.kind AND actor = a.actor
        ))
        OR (t.kind = 'grade_level' AND t.destination IN (
            SELECT grade FROM membership WHERE kind = a.kind AND actor = a.actor
        ))
    )
    JOIN announcements n ON n.id = t.announcement
    WHERE n.doc->>'$.status' = 'published'
      AND (n.doc->>'$.expiresAt' IS NULL OR julianday(n.doc->>'$.expiresAt') > julianday(?2))
)
