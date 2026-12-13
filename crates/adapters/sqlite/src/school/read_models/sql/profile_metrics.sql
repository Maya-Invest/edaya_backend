SELECT json_array(
    (SELECT coalesce(round(sum(r.score*20.0/(CASE WHEN r.max_score>0 THEN r.max_score ELSE 20 END)*r.coefficient)
         /nullif(sum(r.coefficient),0),2),0) FROM grade_scores r JOIN dashboard_grading g USING(assessment,student)
     WHERE r.student=?1 AND g.class IN (SELECT value FROM json_each(?2,'$.grades'))
        AND (?2->>'$.class' IS NULL OR (g.class=?2->>'$.class' AND g.period=?2->>'$.period'))),
    (SELECT round(100.0*avg(m.doc->>'$.status' IN ('present','late')),1) FROM attendance_marks m
     JOIN attendance_sheets a ON a.id=m.sheet WHERE m.student=?1 AND a.class IN (SELECT value FROM json_each(?2,'$.attendance')))
) AS doc
