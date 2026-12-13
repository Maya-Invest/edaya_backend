WITH items AS (
    SELECT l.id,l.doc->>'$.displayLabel' AS label,l.doc->>'$.startsAt' AS starts,
        (nullif(trim(l.doc->>'$.sessionNote',?1),'') IS NOT NULL OR EXISTS(
            SELECT 1 FROM class_subject_progress p JOIN class_subject_matters m ON m.id=p.link
            WHERE p.lesson=l.id AND m.doc->>'$.classSubjectId'=?2)) AS recorded
    FROM lessons l
    WHERE l.doc->>'$.classSubjectId'=?2 AND l.class=?3 AND l.doc->>'$.schoolId'=?4
)
SELECT json_object('id',id,'displayLabel',label,'startsAt',starts,
    'recorded',json(CASE WHEN recorded THEN 'true' ELSE 'false' END)) AS doc
FROM items WHERE (?5='all' OR recorded)
