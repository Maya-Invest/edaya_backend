-- Bound values are the school, profile kind, actor, time and query.
-- The caller adds a role-specific predicate for both counts and page reads.
WITH facts AS (
    SELECT c.*,
        EXISTS (
            SELECT 1 FROM enrolled_families f
            WHERE f.guardian = c.guardian AND (c.student IS NULL OR c.student = f.student)
        ) AS family,
        EXISTS (
            SELECT 1 FROM teaching_relationships t
            JOIN json_each(c.doc, '$.assignmentIds') j ON j.value = t.id
            WHERE t.teacher = c.teacher AND t.student = c.student
              AND t.starts <= julianday(?4) AND t.ends > julianday(?4)
        ) AS teaching,
        EXISTS (
            SELECT 1 FROM conversation_notes m
            WHERE m.thread = c.id
              AND m.sequence > coalesce((
                  SELECT r.through FROM conversation_reads r
                  WHERE r.thread = c.id AND r.kind = ?2 AND r.actor = ?3
              ), 0)
              AND ((?2 = 'guardian' AND m.author <> 'guardian')
                OR (?2 <> 'guardian' AND m.author = 'guardian'))
        ) AS unread
    FROM conversations c
    WHERE c.school = ?1
      AND (?5->>'$.status' IS NULL OR c.status = ?5->>'$.status')
      AND (?5->>'$.destination' IS NULL OR c.destination = ?5->>'$.destination')
      AND (?5->>'$.search' IS NULL OR instr(c.search, ?5->>'$.search') > 0 OR EXISTS (
          SELECT 1 FROM conversation_notes m
          WHERE m.thread = c.id AND instr(m.search, ?5->>'$.search') > 0
      ))
)
