WITH placements AS MATERIALIZED (
    SELECT e.id,e.class,julianday(e.doc->>'$.enrolledAt') AS starts,coalesce(julianday(e.doc->>'$.endedAt'),1e99) AS ends
    FROM enrollments e JOIN classes c ON e.class=c.id
    WHERE e.student=?1 AND c.year=?2 AND julianday(e.doc->>'$.enrolledAt')<julianday(?4)
      AND (e.status='active' OR julianday(e.doc->>'$.endedAt')>julianday(?3))
), lessons_in_range AS MATERIALIZED (
    SELECT id, class, doc FROM lessons
    WHERE class IN (SELECT class FROM placements)
      AND julianday(doc->>'$.startsAt') >= julianday(?3)
      AND julianday(doc->>'$.startsAt') < julianday(?4)
), events AS (
    SELECT id, class, doc, 'lesson' AS kind FROM lessons_in_range
    UNION ALL
    -- An explicit assessment time overrides any linked lesson.
    SELECT id, class, json_remove(doc,'$.lessonSessionId'), 'assessment'
    FROM assessment_events
    WHERE class IN (SELECT class FROM placements)
      AND doc->>'$.startsAt' IS NOT NULL
      AND julianday(doc->>'$.startsAt') >= julianday(?3)
      AND julianday(doc->>'$.startsAt') < julianday(?4)
      AND coalesce(doc->>'$.kind','') <> 'homework' AND doc->>'$.dueAt' IS NULL
    UNION ALL
    SELECT a.id, a.class,
           json_set(a.doc,'$.startsAt',l.doc->>'$.startsAt','$.endsAt',l.doc->>'$.endsAt'), 'assessment'
    FROM lessons_in_range l CROSS JOIN assessment_events a
      -- Preserve the expression index's affinity when matching the lesson ID.
      ON a.doc->>'$.lessonSessionId' = +l.id AND a.class = l.class
    WHERE a.doc->>'$.startsAt' IS NULL
      AND coalesce(a.doc->>'$.kind','') <> 'homework' AND a.doc->>'$.dueAt' IS NULL
), candidates AS (
    SELECT ev.*, julianday(ev.doc->>'$.startsAt') AS moment, ev.doc->>'$.classSubjectId' AS offering
    FROM events ev
)
SELECT json_object('id',v.id,'kind',v.kind,'classGroupId',v.class,'classSubjectId',v.offering,
    'title',coalesce(v.doc->>'$.displayLabel',v.doc->>'$.title',s.doc->>'$.name'),
    'subjectLabel',CASE WHEN v.kind='lesson' THEN coalesce(v.doc->>'$.displayLabel',s.doc->>'$.name') END,
    'teacherName',nullif(trim((t.doc->>'$.firstName')||' '||(t.doc->>'$.lastName')),''),
    'startsAt',v.doc->>'$.startsAt','endsAt',v.doc->>'$.endsAt',
    'lessonSessionId',CASE WHEN v.kind='lesson' THEN v.id ELSE v.doc->>'$.lessonSessionId' END,
    'assessmentId',CASE WHEN v.kind='assessment' THEN v.id END,
    'timetableTeacherIds',json(coalesce(v.doc->>'$.timetableTeacherIds','[]')),
    'status',v.doc->>'$.status'
) AS doc FROM candidates v
LEFT JOIN class_subjects o ON o.id=v.offering AND o.class=v.class
LEFT JOIN subjects s ON s.id=o.subject
LEFT JOIN teachers t ON t.id=v.doc->>'$.timetableTeacherIds[0]'
WHERE EXISTS (
    SELECT 1 FROM placements p WHERE p.class=v.class AND p.starts<=v.moment AND v.moment<p.ends
    AND (v.offering IS NULL OR
        -- Today's lessons stay in view once they start, with or without a roll.
        -- Earlier days need evidence that the student took part.
        (v.moment>=julianday(?6) AND EXISTS(
            SELECT 1 FROM participation_windows w WHERE w.placement=p.id AND w.offering=o.id
            AND w.starts<=v.moment AND w.ends>v.moment)) OR
        (v.moment<julianday(?5) AND (
            (v.kind='lesson' AND EXISTS(
                SELECT 1 FROM attendance_sheets sh WHERE sh.doc->>'$.lessonSessionId'=v.id AND sh.class=v.class
                AND (EXISTS(SELECT 1 FROM attendance_marks m WHERE m.student=?1 AND m.sheet=sh.id)
                  OR ?1 IN (SELECT value FROM json_each(sh.doc,'$.rosterStudentIds')))))
            OR EXISTS(SELECT 1 FROM family_marks m JOIN assessment_events a ON m.assessment=a.id
                WHERE m.student=?1 AND m.year=?2 AND a.class=v.class AND
                CASE WHEN v.kind='assessment' THEN a.id=v.id ELSE a.doc->>'$.lessonSessionId'=v.id END)
        ))
    )
) ORDER BY v.moment,v.kind DESC,v.id
